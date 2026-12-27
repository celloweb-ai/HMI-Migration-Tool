from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import json

import vc_runtime


class RuntimeTests(unittest.TestCase):
    def test_requires_a_single_complete_x64_payload_and_tracks_each_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for version, arch in [("14.9", "x64"), ("14.10", "x64"), ("14.11", "x86")]:
                folder = root / version / arch / "Microsoft.VC143.CRT"
                folder.mkdir(parents=True)
                for filename in vc_runtime.FILES[:-1]:
                    (folder / filename).write_bytes(b"fixture")
            with self.assertRaises(FileNotFoundError):
                vc_runtime.select_payload(root)
            for folder in root.glob("*/*/*.CRT"):
                (folder / vc_runtime.FILES[-1]).write_bytes(b"fixture")
            payload = vc_runtime.select_payload(root)
            self.assertEqual(payload.parents[1].name, "14.10")
            with patch("vc_runtime.locate", return_value=payload), patch(
                "vc_runtime.subprocess.check_output", return_value="14.10"
            ):
                vc_runtime.copy_runtime(root)
            proof = json.loads((root / "vc-runtime.json").read_text())
            self.assertEqual(set(proof["files"]), set(vc_runtime.FILES))
            self.assertNotIn(tmp, str(proof))
