"""Metadata-only promotion must never replace the validated computational graph."""
from pathlib import Path
import sys
import tempfile
import unittest

import onnx
from onnx import TensorProto

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
sys.path.insert(0, str(Path(__file__).resolve().parent))
from promote import promote

from promotion_fixture import fixture, evidence, write
from promotion_gate import load, evidence_contract


class ExtendedPromotionContract(unittest.TestCase):
    def setUp(self):
        # Synthetic attestations use an isolated compiled identity. The actual
        # digest algorithm is tested on a temporary source tree below.
        from unittest.mock import patch
        for name in ("promotion_gate.render_source_digest", "promotion_fixture.render_source_digest", "freeze_evaluation.render_source_digest"):
            mocked = patch(name, return_value="a" * 64)
            mocked.start()
            self.addCleanup(mocked.stop)

    def test_only_identification_metadata_changes_and_repeated_promotion_is_identical(self):
        with tempfile.TemporaryDirectory() as directory:
            source, digest, contract = evidence(directory)
            target = Path(directory)/'bundle.onnx'
            report = promote(source, target, digest, **contract)
            original = onnx.load(source)
            bundled = onnx.load(target)
            self.assertEqual(bundled.model_version, 12)
            self.assertEqual(bundled.domain, '')
            self.assertEqual(bundled.graph.node, original.graph.node)
            self.assertEqual(bundled.graph.initializer, original.graph.initializer)
            self.assertEqual(bundled.graph.input, original.graph.input)
            self.assertEqual(bundled.graph.output, original.graph.output)
            bundled.graph.name = original.graph.name
            bundled.doc_string = original.doc_string
            bundled.domain = original.domain
            bundled.model_version = original.model_version
            self.assertEqual(bundled.SerializeToString(), original.SerializeToString())
            self.assertTrue(report['computational_graph_unchanged'])
            before = target.read_bytes()
            self.assertEqual(promote(source, target, digest, **contract), report)
            self.assertEqual(target.read_bytes(), before)

    def test_unexpected_digest_rejects_before_creating_a_bundle(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)/'source.onnx'
            target = Path(directory)/'bundle.onnx'
            fixture(source)
            with self.assertRaisesRegex(ValueError, 'digest'):
                promote(source, target, '0'*64, data_root=Path(directory)/"missing", run=Path(directory)/"missing", protocol=Path(directory)/"missing")
            self.assertFalse(target.exists())

    def test_existing_different_graph_is_not_overwritten(self):
        with tempfile.TemporaryDirectory() as directory:
            source, digest, contract = evidence(directory)
            target = Path(directory)/'bundle.onnx'
            fixture(target)
            other = onnx.load(target)
            other.graph.node[0].op_type = 'Relu'
            onnx.save(other, target)
            before = target.read_bytes()
            with self.assertRaises(FileExistsError):
                promote(source, target, digest, **contract)
            self.assertEqual(target.read_bytes(), before)

    def test_missing_or_stale_evidence_never_creates_a_bundle(self):
        mutations = {
            "missing review": lambda c: (c["run"] / "visual-review.json").unlink(),
            "stale promotion policy": lambda c: self.change(c["run"] / "evaluation-frozen.json", lambda r: r["promotion_policy_sha256"].update({"report.py":"stale"})),
            "missing frozen promotion policy": lambda c: self.change(c["run"] / "evaluation-frozen.json", lambda r: r.pop("promotion_policy_sha256")),
            "pending review": lambda c: self.change(c["run"] / "visual-review.json", lambda r: r.update(status="pending")),
            "no reviewer": lambda c: self.change(c["run"] / "visual-review.json", lambda r: r.update(reviewer="")),
            "incomplete review": lambda c: self.change(c["run"] / "visual-review.json", lambda r: r["screens"][0].update(reviewed_all_changes=False)),
            "unresolved visual finding": lambda c: self.change(c["run"] / "visual-review.json", lambda r: r["screens"][0].update(findings=["new contour damage"])),
            "protocol changed": lambda c: c["protocol"].write_text("changed policy"),
            "annotations changed": lambda c: self.change(c["data_root"] / "annotations.json", lambda r: r.update(reviewer="different")),
            "test incomplete": lambda c: self.change(c["run"] / "comparison-test/summary.json", lambda r: r["results"].pop()),
            "test hidden damage": lambda c: self.change(c["run"] / "comparison-test/summary.json", lambda r: r["results"][0].update(extra_changes_on_protected_pixels=1)),
            "parity error": lambda c: self.change(c["run"] / "parity/report.json", lambda r: r["errors"]["synthetic"].update(fill_max_error=.001)),
            "final incomplete": lambda c: self.change(c["run"] / "final-render-parity.json", lambda r: r.pop()),
            "no protection measured": lambda c: self.change(c["run"] / "final-render-parity.json", lambda r: r[0].update(protected_final_pixels=0)),
            "final damaged": lambda c: self.change(c["run"] / "final-render-parity.json", lambda r: r[0].update(extra_protected_final_changes=1)),
            "final raster changed": lambda c: (c["run"] / "comparison-test/test1/candidate-final.png").write_bytes(b"stale PNG"),
            "source raster changed": lambda c: (c["data_root"] / "images/test1.png").write_bytes(b"stale PNG"),
            "stale compiled source": lambda c: self.change(c["run"] / "final-render-parity.json", lambda r: r[0].update(render_source_sha256="stale")),
            "stale render controller": lambda c: self.change(c["run"] / "final-render-parity.json", lambda r: r[0].update(controller_sha256="stale")),
            "novelty omitted screen": lambda c: self.change(c["data_root"] / "novelty-audit.json", lambda r: r["comparisons"].pop()),
        }
        for name, mutate in mutations.items():
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                source, digest, contract = evidence(directory)
                target = Path(directory)/"bundle.onnx"
                mutate(contract)
                with self.assertRaises((ValueError, FileNotFoundError, OSError)):
                    promote(source, target, digest, **contract)
                self.assertFalse(target.exists())
                self.assertFalse(target.with_suffix(".json").exists())

    @staticmethod
    def change(path, operation):
        record = load(path); operation(record); write(path, record)

    def test_review_template_is_pending_and_missing_legacy_gate_arguments_are_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            source, digest, contract = evidence(directory)
            pending = evidence_contract(contract["data_root"], contract["run"], contract["protocol"], digest)
            self.assertEqual(pending["status"], "pending")
            self.assertTrue(all(not row["reviewed_all_changes"] and not row["reviewed_final_screen"] for row in pending["screens"]))
            with self.assertRaisesRegex(ValueError,"evidence"): promote(source, Path(directory)/"bundle.onnx", digest)

    def test_changed_preprocessing_and_stale_visual_bindings_are_rejected(self):
        from unittest.mock import patch
        from compare import dependency_hashes
        with tempfile.TemporaryDirectory() as directory:
            source, digest, contract = evidence(directory)
            deps = dependency_hashes(); deps["annotate.py"] = "changed"
            with patch("promotion_gate.dependency_hashes", return_value=deps):
                with self.assertRaisesRegex(ValueError, "stale"):
                    promote(source, Path(directory)/"bundle.onnx", digest, **contract)
            self.change(contract["run"] / "visual-review.json", lambda r: r["bindings"].update(test_summary_sha256="stale"))
            with self.assertRaisesRegex(ValueError, "Visual review is stale"):
                promote(source, Path(directory)/"bundle.onnx", digest, **contract)

    def test_graph_interface_and_external_weights_cannot_bypass_compatibility(self):
        from promote import _require_app_graph
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory)/"source.onnx"; fixture(path)
            original = onnx.load(path)
            _require_app_graph(original)
            changed = onnx.ModelProto(); changed.CopyFrom(original)
            changed.graph.output[1].type.tensor_type.shape.dim[1].dim_value = 3
            with self.assertRaisesRegex(ValueError,"channel"): _require_app_graph(changed)
            changed.CopyFrom(original)
            changed.graph.input[0].type.tensor_type.shape.dim[2].dim_value = 256
            with self.assertRaisesRegex(ValueError,"fixed shape"): _require_app_graph(changed)
            changed.CopyFrom(original)
            tensor = changed.graph.initializer[0]
            tensor.data_location = TensorProto.EXTERNAL
            tensor.external_data.add(key="location",value="private.bin")
            with self.assertRaisesRegex(ValueError,"External"): _require_app_graph(changed)

    def test_freeze_cannot_overwrite_history_and_cli_has_no_legacy_bypass(self):
        from freeze_evaluation import freeze
        import subprocess
        with tempfile.TemporaryDirectory() as directory:
            source, digest, contract = evidence(directory)
            path = contract["run"] / "evaluation-frozen.json"
            previous = path.read_bytes()
            with self.assertRaises((FileExistsError, ValueError)): freeze(contract["data_root"],contract["run"],contract["protocol"],None)
            self.assertEqual(path.read_bytes(),previous)
            target = Path(directory)/"bundle.onnx"
            result = subprocess.run([sys.executable, str(Path(__file__).resolve().parents[1]/"promote.py"), str(source), str(target), "--sha256", digest], capture_output=True,text=True)
            self.assertEqual(result.returncode,2)
            self.assertIn("--data-root",result.stderr)
            self.assertIn("--protocol",result.stderr)
            self.assertFalse(target.exists())
            module_cli = subprocess.run([sys.executable,"-m","tools.model_training.promote","--help"],capture_output=True,text=True)
            self.assertEqual(module_cli.returncode,0,module_cli.stderr)
            self.assertIn("--data-root",module_cli.stdout)

    def test_baseline_pixels_from_another_compiled_revision_are_not_current(self):
        with tempfile.TemporaryDirectory() as directory:
            source, digest, contract = evidence(directory)
            baseline = contract["data_root"] / "app-baseline/validation/complete.json"
            self.change(baseline, lambda row: row.update(render_source_sha256="b"*64))
            with self.assertRaisesRegex(ValueError,"Baseline rendered by another application"):
                promote(source, Path(directory)/"bundle.onnx", digest, **contract)

    def test_compiled_source_digest_covers_added_modules_paths_and_bytes(self):
        from render_identity import render_source_digest
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory); (root/"src").mkdir()
            for name in ["Cargo.toml","Cargo.lock","build.rs","src/main.rs"]: (root/name).write_text(name)
            current = render_source_digest(root)
            (root/"src/new.rs").write_text("new module")
            added = render_source_digest(root)
            self.assertNotEqual(current,added)
            (root/"src/new.rs").rename(root/"src/renamed.rs")
            renamed = render_source_digest(root)
            self.assertNotEqual(added,renamed)
            (root/"Cargo.lock").write_text("new dependencies")
            self.assertNotEqual(renamed,render_source_digest(root))


if __name__ == '__main__':
    unittest.main()
