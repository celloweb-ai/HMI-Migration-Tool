"""Release contracts: related outputs, native UI evidence and interpreter dispatch."""
from contextlib import contextmanager
import ctypes
from ctypes import wintypes
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import tomllib
import unittest
from unittest import mock
import zipfile
import zlib

from package import ROOT, publish_package, ui_smoke_stages, validate_ui_evidence


class RepositoryHygiene(unittest.TestCase):
    def test_ignored_rust_tests_have_explicit_reasons(self):
        unexplained = []
        for path in (ROOT / "src").rglob("*.rs"):
            for line, text in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
                if re.match(r'^\s*#\[\s*ignore\s*(?:=\s*"\s*"\s*)?\]', text):
                    unexplained.append(f"{path.relative_to(ROOT)}:{line}")
        self.assertEqual(unexplained, [])

    def test_deny_does_not_grant_unused_license_exception(self):
        policy = tomllib.loads((ROOT / "deny.toml").read_text(encoding="utf-8"))
        self.assertNotIn("CDLA-Permissive-2.0", policy["licenses"]["allow"])


@contextmanager
def workspace_temporary():
    parent = ROOT / "evidence/tool-tests"
    if not parent.resolve().is_relative_to(ROOT.resolve()):
        raise ValueError("Test evidence escaped the workspace")
    parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="release-validation-", dir=parent) as temporary:
        path = Path(temporary).resolve()
        assert path.is_relative_to(parent.resolve())
        yield path


def png(color=0, width=640, height=360):
    def chunk(kind, payload):
        return (struct.pack(">I", len(payload)) + kind + payload
                + struct.pack(">I", zlib.crc32(kind + payload) & 0xffffffff))
    return (b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress((b"\x00" + bytes([color])*(width*3))*height))
            + chunk(b"IEND", b""))


class NativeUiProofTest(unittest.TestCase):
    def fixture(self, folder):
        stages = ui_smoke_stages()
        self.assertEqual(len(stages), 23)
        hashes, states = {}, []
        contract = json.loads((ROOT / "assets/ui-smoke-stages.json").read_text())
        for i, spec in enumerate(contract["stages"]):
            stage = spec["name"]
            width, height = contract["windows"]["minimum" if spec["minimum_window"] else "default"]
            data = png(i, width, height)
            (folder / (stage + ".png")).write_bytes(data)
            hashes[stage] = hashlib.sha256(data).hexdigest()
            states.append(dict(name=stage,verified=True,observed_step=spec["step"],observed_view=spec["view"],
                observed_pane=spec["pane"],observed_language=spec["language"],observed_theme=spec["theme"],
                observed_zoom=spec["target_zoom"],observed_split=spec["split"],focus_page_id=0,revision=1,
                observed_prepared_pages=3,observed_selected_pages=3,
                observed_help_close_visible=spec.get("help_close_visible"),
                observed_help_close_rect=[100,height-50,width-100,height-16] if spec.get("help_close_visible") else None,
                observed_help_clip_rect=[0,0,width,height] if spec.get("help_close_visible") else None,
                observed_viewport_width=width,observed_viewport_height=height,pixels_per_point=1.,
                screenshot_sha256=hashes[stage],screenshot_width=width,screenshot_height=height))
        proof = dict(schema_version=1,version="4.1.7",errors=[],preferences_written=False,capture_sha256=hashes,
                     stages=states,screenshots=stages,source_exe_sha256="a"*64)
        path = folder / "ui-smoke.json"
        path.write_text(json.dumps(proof), encoding="utf-8")
        return path, proof

    def test_current_native_stages_and_real_files_are_bound_to_the_build(self):
        with workspace_temporary() as folder:
            path, _ = self.fixture(folder)
            result = validate_ui_evidence(path, "4.1.7", "a" * 64)
            self.assertEqual(len(result["verified_captures"]), 23)
            for i, capture in enumerate(result["verified_captures"]):
                self.assertEqual(capture["sha256"], result["stages"][i]["screenshot_sha256"])
                self.assertEqual(capture["dimensions"], [result["stages"][i]["screenshot_width"], result["stages"][i]["screenshot_height"]])

    def test_missing_or_false_observed_help_close_cannot_validate_the_help_stage(self):
        with workspace_temporary() as folder:
            path, proof = self.fixture(folder)
            contract = json.loads((ROOT / "assets/ui-smoke-stages.json").read_text())
            index = next(i for i, stage in enumerate(contract["stages"]) if stage.get("help_close_visible") is True)
            for missing in (False, True):
                changed = json.loads(json.dumps(proof))
                if missing:
                    changed["stages"][index].pop("observed_help_close_visible")
                else:
                    changed["stages"][index]["observed_help_close_visible"] = False
                path.write_text(json.dumps(changed), encoding="utf-8")
                with self.assertRaises(ValueError):
                    validate_ui_evidence(path, "4.1.7", "a" * 64)

    def test_swapped_and_frozen_stages_fail(self):
        with workspace_temporary() as folder:
            path, proof = self.fixture(folder)
            a, b = proof["screenshots"][:2]
            (folder/(a+".png")).write_bytes(png(1))
            (folder/(b+".png")).write_bytes(png(0))
            with self.assertRaisesRegex(ValueError, "binding"):
                validate_ui_evidence(path, "4.1.7", "a"*64)
            (folder/(a+".png")).write_bytes(png(0,proof["stages"][0]["screenshot_width"],proof["stages"][0]["screenshot_height"]))
            proof["capture_sha256"][b] = proof["capture_sha256"][a]
            path.write_text(json.dumps(proof), encoding="utf8")
            with self.assertRaisesRegex(ValueError, "repeated"):
                validate_ui_evidence(path, "4.1.7", "a"*64)

    def test_old_count_missing_duplicate_or_foreign_stage_is_rejected(self):
        with workspace_temporary() as folder:
            path, proof = self.fixture(folder)
            stages = proof["screenshots"]
            for wrong in (stages[:20], stages[:-1], stages[:-1] + [stages[0]],
                          stages[:-1] + ["99-foreign-stage"]):
                path.write_text(json.dumps(dict(proof, screenshots=wrong)), encoding="utf-8")
                with self.assertRaisesRegex(ValueError, "native stages"):
                    validate_ui_evidence(path, "4.1.7", "a" * 64)

    def test_missing_corrupt_or_trailing_png_is_rejected(self):
        with workspace_temporary() as folder:
            path, proof = self.fixture(folder)
            capture = folder / (proof["screenshots"][0] + ".png")
            capture.unlink()
            with self.assertRaisesRegex(ValueError, "missing"):
                validate_ui_evidence(path, "4.1.7", "a" * 64)
            for wrong in (b"not an image", png()[:-1], png() + b"trailing"):
                capture.write_bytes(wrong)
                with self.assertRaises(ValueError):
                    validate_ui_evidence(path, "4.1.7", "a" * 64)

    def test_bad_source_or_failed_run_cannot_supply_evidence(self):
        with workspace_temporary() as folder:
            path, proof = self.fixture(folder)
            for change in ({"source_exe_sha256": "b" * 64}, {"version": "4.1.6"},
                           {"errors": ["capture failed"]}, {"preferences_written": True}):
                path.write_text(json.dumps(dict(proof, **change)), encoding="utf-8")
                with self.assertRaises(ValueError):
                    validate_ui_evidence(path, "4.1.7", "a" * 64)


@contextmanager
def windows_read_lock(path):
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    create = kernel.CreateFileW
    create.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, ctypes.c_void_p,
                       wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
    create.restype = wintypes.HANDLE
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    kernel.CloseHandle.restype = wintypes.BOOL
    handle = create(str(path), 0x80000000, 1, None, 3, 0x80, None)
    if handle == wintypes.HANDLE(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        yield
    finally:
        kernel.CloseHandle(handle)


class RelatedPublicationTest(unittest.TestCase):
    def fixture(self, root, previous):
        destination, staging = root / "portable", root / "staging"
        archive, temporary = root / "portable.zip", root / "new.partial"
        staging.mkdir()
        (staging / "app.exe").write_bytes(b"new payload")
        with zipfile.ZipFile(temporary, "w") as bundle:
            bundle.writestr("portable/app.exe", b"new payload")
        if previous:
            destination.mkdir()
            (destination / "app.exe").write_bytes(b"old payload")
            with zipfile.ZipFile(archive, "w") as bundle:
                bundle.writestr("portable/app.exe", b"old payload")
        return staging, destination, temporary, archive, root

    def test_success_publishes_both_and_preserves_both_previous_outputs(self):
        for previous in (False, True):
            with workspace_temporary() as root:
                args = self.fixture(root, previous)
                publish_package(*args)
                self.assertEqual((args[1] / "app.exe").read_bytes(), b"new payload")
                with zipfile.ZipFile(args[3]) as bundle:
                    self.assertEqual(bundle.read("portable/app.exe"), b"new payload")
                self.assertFalse(args[0].exists() or args[2].exists())
                self.assertEqual(len(list((root / "previous-packages").glob("*"))), 2 if previous else 0)
                self.assertFalse((root / ".hmi-package-publish.lock").exists())

    def test_second_swap_failure_restores_old_pair_or_original_absence(self):
        for previous in (False, True):
            with workspace_temporary() as root:
                args = self.fixture(root, previous)
                original = Path.rename

                def rename(path, destination):
                    if path == args[2] and destination == args[3]:
                        raise PermissionError("Simulated second publication swap failure")
                    return original(path, destination)

                with mock.patch.object(Path, "rename", rename):
                    with self.assertRaises(PermissionError):
                        publish_package(*args)
                self.assertTrue(args[0].is_dir() and args[2].is_file())
                if previous:
                    self.assertEqual((args[1] / "app.exe").read_bytes(), b"old payload")
                    with zipfile.ZipFile(args[3]) as bundle:
                        self.assertEqual(bundle.read("portable/app.exe"), b"old payload")
                else:
                    self.assertFalse(args[1].exists() or args[3].exists())
                self.assertFalse((root / ".hmi-package-publish.lock").exists())

    @unittest.skipUnless(os.name == "nt", "Requires a real Windows sharing lock")
    def test_locked_existing_zip_does_not_publish_a_new_directory(self):
        with workspace_temporary() as root:
            args = self.fixture(root, True)
            before = args[3].read_bytes()
            with windows_read_lock(args[3]):
                with self.assertRaises(OSError):
                    publish_package(*args)
            self.assertEqual((args[1] / "app.exe").read_bytes(), b"old payload")
            self.assertEqual(args[3].read_bytes(), before)
            self.assertTrue(args[0].is_dir() and args[2].is_file())
            self.assertFalse((root / ".hmi-package-publish.lock").exists())

    def test_another_publisher_or_escaped_path_cannot_mutate_outputs(self):
        with workspace_temporary() as root:
            args = self.fixture(root, True)
            lock = root / ".hmi-package-publish.lock"
            lock.write_text("other publisher", encoding="utf-8")
            with self.assertRaisesRegex(RuntimeError, "already active"):
                publish_package(*args)
            self.assertEqual(lock.read_text(encoding="utf-8"), "other publisher")
            self.assertEqual((args[1] / "app.exe").read_bytes(), b"old payload")
            lock.unlink()
            with self.assertRaises(ValueError):
                publish_package(args[0], root.parent / "outside", *args[2:])
            self.assertFalse(lock.exists())


POWERSHELL_HARNESS = r'''
param([string]$Validator, [string]$Ledger, [string]$Mode)
$ErrorActionPreference = 'Stop'
$global:AuditToolCalls = [Collections.Generic.List[object]]::new()
function Write-AuditCall([string]$Name, [string[]]$Arguments) {
    $global:AuditToolCalls.Add([pscustomobject]@{program=$Name; arguments=$Arguments})
    $global:LASTEXITCODE = 0
}
function Invoke-MainPython { Write-AuditCall main-python $args; 'Mock main Python' }
function Invoke-TrainingPython { Write-AuditCall training-python $args; 'Mock research Python' }
function python { Write-AuditCall unexpected-python $args; $global:LASTEXITCODE = 93 }
function git { Write-AuditCall git $args; if ($args[0] -eq 'rev-parse') { '0' * 40 } }
function rustc { Write-AuditCall rustc $args; 'rustc 1.99.1 (dispatch fixture)' }
function cargo { Write-AuditCall cargo $args; 'Mock Cargo (not executed)' }
function pwsh { Write-AuditCall pwsh $args; 'Mock installer test (not executed)' }
$parameters = @{Python='Invoke-MainPython'; TrainingPython='Invoke-TrainingPython';
    Baseline=($Mode -ne 'full'); OfflineAssets=($Mode -eq 'baseline-offline')}
try { & $Validator @parameters }
finally { $global:AuditToolCalls | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $Ledger -Encoding utf8 }
'''


@unittest.skipUnless(os.name == "nt" and shutil.which("pwsh"), "Requires PowerShell 7 on Windows")
class PythonDispatchTest(unittest.TestCase):
    def test_selected_interpreters_receive_every_baseline_and_release_command(self):
        for mode in ("baseline-offline", "baseline-provision", "full"):
            with workspace_temporary() as folder:
                (folder / "tools").mkdir()
                (folder / "runtime").mkdir()
                (folder / "release").mkdir()
                (folder / "Cargo.toml").write_text('[package]\nversion = "4.1.7"\n', encoding="utf-8")
                (folder / "Cargo.lock").write_text("# dispatch fixture\n", encoding="utf-8")
                (folder / "runtime/asset-manifest.json").write_text("{}", encoding="utf-8")
                validator = folder / "tools/verify_release_local.ps1"
                shutil.copy2(ROOT / "tools/verify_release_local.ps1", validator)
                harness, ledger = folder / "harness.ps1", folder / "calls.json"
                harness.write_text(POWERSHELL_HARNESS, encoding="utf-8")
                result = subprocess.run([shutil.which("pwsh"), "-NoProfile", "-NonInteractive", "-File",
                                         str(harness), "-Validator", str(validator), "-Ledger", str(ledger),
                                         "-Mode", mode], capture_output=True, text=True, timeout=30)
                self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
                calls = json.loads(ledger.read_text(encoding="utf-8-sig"))
                programs = [call["program"] for call in calls]
                self.assertNotIn("unexpected-python", programs)
                self.assertEqual(programs.count("training-python"), 1)
                audits = [c["program"] for c in calls if "tools/check_dependency_health.py" in c["arguments"]]
                self.assertEqual(audits, ["main-python"] if mode == "full" else [])
                expected = 5 if mode == "baseline-offline" else 6 if mode == "baseline-provision" else 12
                self.assertEqual(programs.count("main-python"), expected)
                reports = list((folder / "evidence").glob("local-*/manifest.json"))
                self.assertEqual(len(reports), 1)
                self.assertTrue(json.loads(reports[0].read_text(encoding="utf-8-sig"))["passed"])


if __name__ == "__main__":
    unittest.main()
