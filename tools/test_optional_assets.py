"""Hermetic regression checks for optional local model provisioning."""
import hashlib
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import fetch_assets

class OptionalAssetsTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(prefix="hmi-optional-model-")
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.destination = self.root / "destination"
        self.destination.mkdir()
        self.asset = {"name": "local.onnx", "sha256": hashlib.sha256(b"model").hexdigest()}
        self.manifest = {"local_optional_assets": [self.asset]}

    def test_optional_absence_never_downloads_or_fails(self):
        with patch.object(fetch_assets, "ROOT", self.root), patch.object(fetch_assets.urllib.request, "urlopen", side_effect=AssertionError("network accessed")):
            fetch_assets.provision_optional(self.destination, self.manifest)
        self.assertEqual(list(self.destination.iterdir()), [])

    def test_valid_local_model_is_copied_and_corruption_is_rejected(self):
        source = self.root / "runtime/models/local.onnx"
        source.parent.mkdir(parents=True)
        source.write_bytes(b"model")
        with patch.object(fetch_assets, "ROOT", self.root):
            fetch_assets.provision_optional(self.destination, self.manifest)
            self.assertEqual((self.destination / "local.onnx").read_bytes(), b"model")
            (self.destination / "local.onnx").write_bytes(b"corrupt")
            with self.assertRaisesRegex(RuntimeError, "SHA256 mismatch"):
                fetch_assets.provision_optional(self.destination, self.manifest)

    def test_optional_paths_cannot_escape_the_models_directory(self):
        self.asset["name"] = "../outside.onnx"
        with self.assertRaisesRegex(RuntimeError, "Invalid optional filename"):
            fetch_assets.provision_optional(self.destination, self.manifest)

if __name__ == "__main__":
    unittest.main()
