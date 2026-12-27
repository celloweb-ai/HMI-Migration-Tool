import copy
import json
from pathlib import Path
import sys
import tempfile
import unittest
from PIL import Image

sys.path.insert(0,str(Path(__file__).resolve().parents[1]))
from freeze_evaluation import require_safe_validation
from report import paired_page_bootstrap,relevance_gate,gallery


class EvaluationGates(unittest.TestCase):
    def summary(self):
        rows=[{"target_pixels":100,"current_cleared_pixels":80,"candidate_cleared_pixels":90} for _ in range(8)]
        return {"split":"validation","screens":8,"results":rows,"improved_screens":8,"relative_residual_reduction":.5,
                "sums":{"target_pixels":800,"extra_changes_on_preserve_pixels":0,
                        "extra_changes_on_dark_ink":0,"extra_changes_on_protected_pixels":0}}

    def test_validation_cannot_be_frozen_with_new_preservation_damage(self):
        good=self.summary();require_safe_validation(good)
        for key in ["extra_changes_on_preserve_pixels","extra_changes_on_dark_ink","extra_changes_on_protected_pixels"]:
            bad=copy.deepcopy(good);bad["sums"][key]=1
            with self.assertRaisesRegex(ValueError,"preservation damage"):require_safe_validation(bad)
        good["split"]="test"
        with self.assertRaisesRegex(ValueError,"completed validation"):require_safe_validation(good)
        incomplete=self.summary();incomplete["results"]=incomplete["results"][:-1]
        with self.assertRaisesRegex(ValueError,"incomplete"):require_safe_validation(incomplete)

    def test_low_gain_or_concentrated_gain_does_not_pass_the_declared_gate(self):
        summary=self.summary();bootstrap=paired_page_bootstrap(summary["results"])
        self.assertTrue(relevance_gate(summary,bootstrap)["passed"])
        for key,value in [("relative_residual_reduction",.249),("improved_screens",2)]:
            bad=copy.deepcopy(summary);bad[key]=value
            self.assertFalse(relevance_gate(bad,bootstrap)["passed"])
        bootstrap["difference_95pct_interval"]=[0.,.1]
        self.assertFalse(relevance_gate(summary,bootstrap)["passed"])

    def test_empty_annotated_evaluation_never_passes(self):
        summary=self.summary();summary["sums"]["target_pixels"]=0
        bootstrap=paired_page_bootstrap([])
        self.assertFalse(relevance_gate(summary,bootstrap)["passed"])
        self.assertIsNone(bootstrap["difference_95pct_interval"])

    def test_validation_and_test_galleries_share_the_review_folder(self):
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary)/"data";run=Path(temporary)/"run"
            baseline=root/"app-baseline"/"sample";baseline.mkdir(parents=True)
            for filename in ["prepared.png","current-native.png"]:
                Image.new("RGB",(64,64),(192,192,192)).save(baseline/filename)
            for split in ["validation","test"]:
                comparison=run/("comparison-"+split)
                sample=comparison/"sample";sample.mkdir(parents=True)
                Image.new("RGB",(64,64),(192,192,192)).save(sample/"candidate-native.png")
                summary={"results":[{"sample":"sample","decisions":[{"bbox":[20,20,8,8],"confidence":.99,"changed_pixels":16}]}]}
                (comparison/"summary.json").write_text(json.dumps(summary))
                self.assertEqual(gallery(root,run,split),1)
                self.assertTrue((run/"visual-review"/(split+"-01.png")).is_file())




class FrozenEvidence(unittest.TestCase):
    def test_complete_evidence_is_bound_to_candidate_pixels_and_protocol(self):
        from compare import dependency_hashes
        from freeze_evaluation import freeze, sha
        from promote import require_evidence

        def write(path, obj):
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(json.dumps(obj))

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "data"
            run = Path(tmp) / "run"
            run.mkdir()
            protocol = Path(tmp) / "protocol"
            protocol.write_text("Synthetic evidence only")
            source = run / "canvas_fill_candidate.onnx"
            source.write_bytes(b"candidate")
            model = sha(source)
            samples = [dict(id=str(i), document=str(i), pdf_sha256=str(i), family=str(i),
                            rgb_sha256=str(i), split=split)
                       for i, split in enumerate(["train","validation","test","test","test"])]
            write(root / "manifest.json", {"samples":samples})
            manifest = sha(root / "manifest.json")
            write(root / "annotations.json", {"manifest_sha256":manifest})
            write(root / "novelty-audit.json", dict(passed=True, manifest_sha256=manifest,
                  comparisons=[{"sample":s["id"]} for s in samples if s["split"] == "test"]))
            write(root / "split-audit.json", dict(test_document_held_out=True,
                  near_duplicate_candidates=[], manifest_sha256=manifest))
            deps = dependency_hashes()
            write(run / "run.json", dict(onnx_sha256=model, source_manifest_sha256=manifest,
                  annotations_sha256=sha(root/"annotations.json"),
                  novelty_audit_sha256=sha(root/"novelty-audit.json"),
                  training_source_sha256=deps["train.py"]))
            write(run / "parity/report.json", dict(passed=True, model_sha256=model,
                  original_weights_identical=True, errors={"sample":{"error":0.0}}))
            final = []
            for split in ["validation","test"]:
                rows = []
                folder = run / ("comparison-" + split)
                for sample in samples:
                    if sample["split"] != split:
                        continue
                    sid = sample["id"]
                    target = folder / sid / "candidate-native.png"
                    target.parent.mkdir(parents=True)
                    Image.new("RGB", (40,40)).save(target)
                    metrics = dict(target_pixels=100, current_cleared_pixels=50, candidate_cleared_pixels=80,
                                   extra_changes_on_preserve_pixels=0, extra_changes_on_dark_ink=0,
                                   extra_changes_on_protected_pixels=0)
                    rows.append(dict(metrics, sample=sid, candidate_native_sha256=sha(target),
                                     model_sha256=model, reference_model_sha256=None,
                                     controller_sha256=deps["compare.py"], dependencies_sha256=deps))
                    final.append(dict(split=split,sample=sid,candidate_native_sha256=sha(target),
                                      baseline_preview_pixel_exact=True,extra_protected_final_changes=0))
                summary = dict(threshold=.95, split=split, screens=len(rows), results=rows,
                               sums={k:sum(row[k] for row in rows) for k in metrics})
                if split == "test":
                    summary["freeze_sha256"] = sha(run / "evaluation-frozen.json")
                write(folder / "summary.json", summary)
                if split == "validation":
                    freeze(root,run,protocol,None)
            write(run / "final-render-parity.json", final)
            self.assertEqual(require_evidence(source,root,protocol), sha(run / "evaluation-frozen.json"))
            target.write_bytes(b"different")
            with self.assertRaisesRegex(ValueError, "render changed"):
                require_evidence(source,root,protocol)
            protocol.write_text("altered protocol")
            with self.assertRaisesRegex(ValueError, "freeze"):
                require_evidence(source,root,protocol)


if __name__ == "__main__":
    unittest.main()
