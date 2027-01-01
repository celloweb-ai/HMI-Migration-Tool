from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import json

import vc_runtime


class RuntimeTests(unittest.TestCase):
    def test_only_complete_supported_visual_studio_installations_supply_the_runtime(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict(
            "os.environ", {"ProgramFiles(x86)": tmp}
        ), patch("vc_runtime.subprocess.check_output") as discover:
            install = Path(tmp) / "VS Community"
            payload = install / "VC/Redist/MSVC/14.44/x64/Microsoft.VC143.CRT"
            payload.mkdir(parents=True)
            for name in vc_runtime.FILES:
                (payload / name).touch()
            discover.return_value = "relative\n"
            with self.assertRaises(FileNotFoundError):
                vc_runtime.locate()
            discover.return_value = f"{Path(tmp) / 'other'}\n{install}\n"
            self.assertEqual(vc_runtime.locate(), payload)
            command = discover.call_args.args[0]
            self.assertEqual(command[command.index("-version") + 1], "[17.0,19.0)")
            self.assertNotIn("-requires", command)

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


class CurrentStudioRuntimeTests(unittest.TestCase):
    def test_vs2026_layout_is_supported_without_relaxing_complete_x64_payload(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict("os.environ", {"ProgramFiles(x86)": tmp}), patch("vc_runtime.subprocess.check_output") as discover:
            install = Path(tmp) / "Microsoft Visual Studio/18/Enterprise"
            payload = install / "VC/Redist/MSVC/14.50.123/x64/Microsoft.VC145.CRT"
            payload.mkdir(parents=True)
            for name in vc_runtime.FILES:
                (payload / name).write_bytes(b"synthetic")
            discover.return_value = str(install)
            self.assertEqual(vc_runtime.locate(), payload)
            (payload / vc_runtime.FILES[-1]).unlink()
            with self.assertRaises(FileNotFoundError):
                vc_runtime.locate()
