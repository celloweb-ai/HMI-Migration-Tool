"""Metadata-only promotion must never replace the validated computational graph."""
import hashlib
from pathlib import Path
import sys
import tempfile
import unittest

import onnx
from onnx import TensorProto, helper

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from promote import promote, _rewrite_metadata, check_comparison


def fixture(path, value=1):
    graph = helper.make_graph(
        [helper.make_node('Identity', ['input'], ['output'])], 'source_graph',
        [helper.make_tensor_value_info('input', TensorProto.FLOAT, [1, 3, 192, 192])],
        [helper.make_tensor_value_info('output', TensorProto.FLOAT, [1, 3, 192, 192])])
    model = helper.make_model(graph, opset_imports=[helper.make_opsetid('', 13)])
    model.doc_string = 'source metadata'
    model.domain = 'source.domain'
    model.model_version = value
    onnx.save(model, path)
    return hashlib.sha256(path.read_bytes()).hexdigest()


class PromotionContract(unittest.TestCase):
    def test_only_identification_metadata_changes_and_repeated_promotion_is_identical(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)/'source.onnx'
            target = Path(directory)/'bundle.onnx'
            digest = fixture(source)
            report = _rewrite_metadata(source, target, digest, "fixture")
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
            self.assertEqual(_rewrite_metadata(source, target, digest, "fixture"), report)
            self.assertEqual(target.read_bytes(), before)

    def test_unexpected_digest_rejects_before_creating_a_bundle(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)/'source.onnx'
            target = Path(directory)/'bundle.onnx'
            fixture(source)
            with self.assertRaisesRegex(ValueError, 'digest'):
                promote(source, target, '0'*64)
            self.assertFalse(target.exists())

    def test_missing_evaluation_blocks_promotion_before_any_write(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)/"source.onnx"
            target = Path(directory)/"bundle.onnx"
            with self.assertRaisesRegex(ValueError, "evidence"):
                promote(source, target, fixture(source))
            self.assertFalse(target.exists())

    def test_aggregate_cannot_hide_missing_or_damaged_screens(self):
        identity = dict(model_sha256="a", controller_sha256="b",
                        dependencies_sha256={}, reference_model_sha256=None)
        row = dict(identity, sample="x", extra_changes_on_preserve_pixels=1,
                   extra_changes_on_protected_pixels=0, extra_changes_on_dark_ink=0)
        summary = dict(results=[row], screens=1, split="validation", threshold=.95)
        data = [dict(id="x", split="validation")]
        with self.assertRaisesRegex(ValueError, "damage"):
            check_comparison(summary, "validation", data, identity)
        with self.assertRaisesRegex(ValueError, "coverage"):
            check_comparison(summary, "validation", data+[dict(id="y", split="validation")], identity)

    def test_existing_different_graph_is_not_overwritten(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)/'source.onnx'
            target = Path(directory)/'bundle.onnx'
            digest = fixture(source)
            fixture(target)
            other = onnx.load(target)
            other.graph.node[0].op_type = 'Relu'
            onnx.save(other, target)
            before = target.read_bytes()
            with self.assertRaises(FileExistsError):
                _rewrite_metadata(source, target, digest, "fixture")
            self.assertEqual(target.read_bytes(), before)


if __name__ == '__main__':
    unittest.main()
