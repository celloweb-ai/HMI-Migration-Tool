"""Synthetic bounds/provenance tests; no Windows context or driver is executed."""
from copy import deepcopy
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import windows_test_gl as gl


def sha(data):
    return hashlib.sha256(data).hexdigest()


def fake_pe(label):
    data = bytearray(128)
    data[:2] = b"MZ"
    struct.pack_into("<I", data, 60, 64)
    data[64:70] = b"PE\0\0\x64\x86"
    return bytes(data) + label.encode()


class TestRendererTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.spec = deepcopy(gl.manifest())
        self.payloads = {s["name"]: fake_pe(s["name"]) for s in self.spec["files"]}
        for s in self.spec["files"]:
            data = self.payloads[s["name"]]
            s.update(size=len(data), sha256=sha(data))
        self.spec["licenses"] = []
        self.archive = self.root / "synthetic.7z"
        self.archive.write_bytes(b"Synthetic archive boundary, not a real release")
        self.spec["archive"].update(size=self.archive.stat().st_size, sha256=sha(self.archive.read_bytes()))
        mock = patch.object(gl, "manifest", return_value=self.spec)
        mock.start(); self.addCleanup(mock.stop)

    def extraction(self, command, **kwargs):
        self.assertEqual(command[:3], ["7z-synthetic", "e", "-so"])
        name = next(s["name"] for s in self.spec["files"] if s["member"] == command[-1])
        kwargs["stdout"].write(self.payloads[name])

    def provision(self):
        destination = self.root / "private-driver"
        with patch.object(gl.subprocess, "run", side_effect=self.extraction) as extract:
            gl.provision(destination, archive=self.archive, seven_zip="7z-synthetic")
        self.assertEqual(extract.call_count, 2)
        return destination

    def test_exact_members_only_then_verified_private_staging(self):
        driver = self.provision()
        self.assertEqual({p.name for p in driver.glob("*.dll")}, gl.DRIVER_NAMES)
        runtime = self.root / "evidence/.source-ui-runtime-test"
        runtime.mkdir(parents=True)
        (runtime / "app.exe").write_bytes(b"unchanged original fixture")
        result = gl.stage_driver(driver, runtime)
        self.assertEqual(result["files"], {s["name"]: s["sha256"] for s in self.spec["files"]})
        gl.verify_driver(runtime, runtime=True)
        self.assertEqual((runtime / "app.exe").read_bytes(), b"unchanged original fixture")
        self.assertFalse(any(p.suffix in (".cmd", ".exe") for p in driver.rglob("*")))

    def test_bad_archive_digest_blocks_7zip_and_creates_no_destination(self):
        self.archive.write_bytes(b"X" * self.spec["archive"]["size"])
        destination = self.root / "reject"
        with patch.object(gl.subprocess, "run") as extract:
            with self.assertRaisesRegex(ValueError, "pinned manifest"):
                gl.provision(destination, archive=self.archive, seven_zip="7z-synthetic")
        extract.assert_not_called()
        self.assertFalse(destination.exists())

    def test_download_size_bounds_fail_before_extraction(self):
        import io
        for count in (self.spec["archive"]["size"] - 1, self.spec["archive"]["size"] + 1):
            with self.subTest(bytes=count), patch.object(gl.urllib.request, "urlopen", return_value=io.BytesIO(b"X" * count)), patch.object(gl.subprocess, "run") as extract:
                destination = self.root / str(count)
                with self.assertRaises(ValueError):
                    gl.provision(destination, seven_zip="7z-synthetic")
                extract.assert_not_called()
                self.assertFalse(destination.exists())

    def test_notice_hash_is_verified_before_driver_use(self):
        driver = self.provision()
        notice = driver / "licenses/notice.txt"
        notice.write_bytes(b"original synthetic notice")
        self.spec["licenses"] = [{"path": "licenses/notice.txt", "sha256": sha(notice.read_bytes())}]
        gl.verify_driver(driver)
        notice.write_bytes(b"changed notice")
        with self.assertRaisesRegex(ValueError, "license"):
            gl.verify_driver(driver)

    def test_wrong_member_hash_or_architecture_is_not_promoted(self):
        for mode in ("hash", "architecture"):
            with self.subTest(mode=mode):
                name = self.spec["files"][0]["name"]
                original = self.payloads[name]
                altered = bytearray(original)
                altered[68:70] = b"\x4c\x01"  # x86 is not a compatible driver.
                self.payloads[name] = bytes(altered)
                if mode == "architecture":
                    self.spec["files"][0]["sha256"] = sha(self.payloads[name])
                destination = self.root / mode
                with patch.object(gl.subprocess, "run", side_effect=self.extraction):
                    with self.assertRaises(ValueError):
                        gl.provision(destination, archive=self.archive, seven_zip="7z-synthetic")
                self.assertFalse(destination.exists())
                self.payloads[name] = original
                self.spec["files"][0]["sha256"] = sha(original)

    def test_unknown_dll_and_driver_mutation_are_rejected(self):
        driver = self.provision()
        unexpected = driver / "unexpected.dll"
        unexpected.write_bytes(b"unlisted")
        with self.assertRaisesRegex(ValueError, "exactly"):
            gl.verify_driver(driver)
        unexpected.unlink()
        (driver / "opengl32.dll").write_bytes(b"mutation")
        with self.assertRaisesRegex(ValueError, "pinned manifest"):
            gl.verify_driver(driver)

    def test_existing_destination_and_existing_runtime_driver_are_never_overwritten(self):
        driver = self.provision()
        with self.assertRaisesRegex(ValueError, "must be new"):
            gl.provision(driver, archive=self.archive, seven_zip="7z-synthetic")
        runtime = self.root / "runtime"; runtime.mkdir()
        existing = runtime / "opengl32.dll"; existing.write_bytes(b"preserve")
        with self.assertRaisesRegex(ValueError, "replace"):
            gl.stage_driver(driver, runtime)
        self.assertEqual(existing.read_bytes(), b"preserve")

    def test_real_version_vendor_and_renderer_predicate_has_no_override_escape(self):
        good = {"version": "4.5 (Compatibility Profile) Mesa 26.3.3", "vendor": "Mesa", "renderer": "llvmpipe (LLVM 23.1.8, 256 bits)"}
        gl.check_renderer_strings(good)
        for change in ({"version": "1.1 Mesa"}, {"version": "OpenGL ES 3.0 Mesa"}, {"renderer": "Microsoft GDI Generic"}, {"vendor": "other", "version": "4.5 vendor"}, {"version": ""}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                gl.check_renderer_strings({**good, **change})
        for name in gl.FORBIDDEN_OVERRIDES:
            with self.subTest(name=name), self.assertRaisesRegex(ValueError, "forbidden"):
                gl.renderer_environment({name.lower(): "4.6"})
        environment = gl.renderer_environment({"SENTINEL": "preserved", "GALLIUM_DRIVER": "d3d12"})
        self.assertEqual(environment["SENTINEL"], "preserved")
        self.assertEqual(environment["GALLIUM_DRIVER"], "llvmpipe")
        self.assertFalse(any(name in environment for name in gl.FORBIDDEN_OVERRIDES))

    def test_probe_failure_preserves_json_log_and_never_turns_into_success(self):
        report = self.root / "windows-opengl.json"
        def failure(command, **kwargs):
            kwargs["stdout"].write("synthetic native failure\n")
            raise subprocess.CalledProcessError(1, command)
        with patch.object(gl.subprocess, "run", side_effect=failure) as native:
            with self.assertRaises(subprocess.CalledProcessError):
                gl.probe(self.root, report)
        self.assertEqual(native.call_count, 1)
        self.assertFalse(json.loads(report.read_text())["passed"])
        self.assertIn("synthetic native failure", report.with_suffix(".log").read_text())
        with self.assertRaisesRegex(ValueError, "must be new"):
            gl.probe(self.root, report)

    @unittest.skipIf(os.name == "nt", "Platform-negative case is for non-Windows hosts")
    def test_linux_is_explicitly_not_a_native_windows_pass(self):
        with self.assertRaisesRegex(RuntimeError, "Windows x64"):
            gl.native_probe(self.root)


if __name__ == "__main__":
    unittest.main()
