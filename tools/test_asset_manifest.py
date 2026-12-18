"""The distributor copies only pinned OCR/runtime assets, never unlisted models."""
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import fetch_assets


class AssetManifestTest(unittest.TestCase):
    def test_only_manifest_assets_are_provisioned_offline(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            runtime = root / "runtime"
            runtime.mkdir()
            destination = root / "models"
            destination.mkdir()
            data = b"verified asset"
            asset = {"name": "ocr-model.onnx", "sha256": hashlib.sha256(data).hexdigest()}
            (runtime / "asset-manifest.json").write_text(json.dumps({"assets": [asset]}), encoding="utf-8")
            (destination / asset["name"]).write_bytes(data)
            # An unrelated local weight is not a distribution input.
            (runtime / "unlisted.onnx").write_bytes(b"private")
            with patch.object(fetch_assets, "ROOT", root), patch.object(fetch_assets.urllib.request, "urlopen", side_effect=AssertionError("network accessed")):
                fetch_assets.provision(destination, offline=True)
            self.assertEqual({p.name for p in destination.iterdir()}, {asset["name"], "manifest.json"})
            (destination / asset["name"]).write_bytes(b"corrupt")
            with patch.object(fetch_assets, "ROOT", root), self.assertRaisesRegex(RuntimeError, "Missing or corrupt"):
                fetch_assets.provision(destination, offline=True)

    def test_current_manifest_retains_required_ocr_models_and_runtime(self):
        root = Path(__file__).resolve().parents[1]
        manifest = json.loads((root / "runtime/asset-manifest.json").read_text(encoding="utf-8"))
        self.assertEqual(set(manifest), {"schema", "assets"} if "schema" in manifest else {"assets"})
        names = {a["name"] for a in manifest["assets"]}
        self.assertTrue({"pp-ocrv6_tiny_det.onnx", "pp-ocrv6_small_rec.onnx", "ppocrv6_dict.txt", "onnxruntime.dll"} <= names)
