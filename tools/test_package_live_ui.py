"""Live-UI orchestration uses distinct byte identities and gates real package commits.

Native drawing and signature APIs are mocked here; Windows CI supplies that proof.
"""
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import package
from vc_runtime import FILES


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


class LiveUiPackageTests(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory()
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        (self.root / "runtime").mkdir()
        self.qa = self.root / "evidence/windows-ui-test"
        self.qa.mkdir(parents=True)
        self.source = self.root / "target/custom-release/hmi-migration-tool.exe"
        self.source.parent.mkdir(parents=True)
        self.source.write_bytes(b"synthetic Cargo bytes")
        self.packaged = self.root / "release/staging/HMI_Migration_Tool.exe"
        self.packaged.parent.mkdir(parents=True)
        self.packaged.write_bytes(b"same app with distinct icon resource bytes")
        models = self.packaged.parent / "models"
        models.mkdir()
        (models / "onnxruntime.dll").write_bytes(b"canonical Windows runtime fixture")
        self.manifest = {"assets": [{"name": "onnxruntime.dll", "sha256": digest(models / "onnxruntime.dll")} ]}
        (self.root / "runtime/asset-manifest.json").write_text(json.dumps(self.manifest))
        (models / "manifest.json").write_text(json.dumps(self.manifest))
        crt = {"files": {}}
        for name in FILES:
            file = self.packaged.parent / name
            file.write_bytes(name.encode())
            crt["files"][name] = {"sha256": digest(file)}
        (self.packaged.parent / "vc-runtime.json").write_text(json.dumps(crt))
        (self.packaged.parent / "pdfium.dll").write_bytes(b"canonical PDFium fixture")
        self.calls = []
        mocked = patch.object(package, "ROOT", self.root)
        mocked.start(); self.addCleanup(mocked.stop)
        mocked = patch("asset_readiness.wait_for_assets", return_value={"passed": True, "assets": 1})
        mocked.start(); self.addCleanup(mocked.stop)
        mocked = patch.object(package, "validate_ui_evidence", side_effect=self.validate)
        mocked.start(); self.addCleanup(mocked.stop)

    def accept(self, executable, output):
        self.calls.append(Path(executable))
        output.mkdir()
        (output / "native-run.log").write_text("Synthetic native invocation boundary, not GUI proof")
        proof = {"version": "4.1.14", "source_exe_sha256": digest(executable),
                 "screenshots": [f"stage-{i}" for i in range(23)]}
        (output / "ui-smoke.json").write_text(json.dumps(proof))
        return proof

    def validate(self, path, version, expected):
        proof = json.loads(path.read_text())
        self.assertEqual(proof["source_exe_sha256"], expected)
        self.assertEqual(proof["version"], version)
        self.assertEqual(len(proof["screenshots"]), 23)
        return proof

    def run_gate(self):
        return package.run_live_ui_acceptance(self.source, digest(self.source), self.packaged, self.qa, "4.1.14")

    def test_two_fresh_runs_bind_the_original_source_copy_and_post_icon_bytes(self):
        original = self.source.read_bytes()
        with patch("accept_ui.accept", side_effect=self.accept) as native:
            result = self.run_gate()
        self.assertEqual(native.call_count, 2)
        self.assertNotEqual(self.calls[0], self.source)
        self.assertNotEqual(self.calls[0].parent, self.source.parent)
        self.assertEqual(self.calls[0].read_bytes(), original)
        self.assertEqual(self.calls[1], self.packaged.resolve())
        self.assertFalse((self.source.parent / "models").exists())
        self.assertEqual(self.source.read_bytes(), original)
        self.assertTrue(result["passed"])
        self.assertEqual((result["source_stages"], result["packaged_stages"]), (23, 23))
        self.assertNotEqual(result["source_exe_sha256"], result["packaged_exe_sha256"])
        self.assertEqual(result["source_copy"]["copy_sha256"], digest(self.source))
        self.assertEqual(json.loads((self.packaged.parent / "ui-smoke-source.json").read_text())["source_exe_sha256"], digest(self.source))
        self.assertEqual(json.loads((self.packaged.parent / "ui-smoke.json").read_text())["source_exe_sha256"], digest(self.packaged))

    def test_second_native_run_failure_prevents_sha_zip_and_publication(self):
        final = self.root / "release/HMI_Migration_Tool_4.1.14_Windows_x64"
        final.mkdir(); (final / "old.exe").write_bytes(b"preserve previous")
        archive = final.with_name(final.name + "_Portatil.zip")
        archive.write_bytes(b"previous archive")
        def native(executable, output):
            if self.calls:
                self.calls.append(Path(executable))
                output.mkdir(); (output / "native-run.log").write_text("synthetic late GUI failure")
                raise RuntimeError("second GUI failed")
            return self.accept(executable, output)
        with patch("accept_ui.accept", side_effect=native), patch.object(package, "publish_package") as publish:
            with self.assertRaisesRegex(RuntimeError, "second GUI failed"):
                package.finalize_package(self.packaged.parent, final, "4.1.14", ui_acceptance=self.run_gate)
        publish.assert_not_called()
        self.assertFalse((self.packaged.parent / "SHA256SUMS.txt").exists())
        self.assertEqual(archive.read_bytes(), b"previous archive")
        self.assertEqual((final / "old.exe").read_bytes(), b"preserve previous")
        report = json.loads((self.qa / "ui-acceptance.json").read_text())
        self.assertFalse(report["passed"])
        self.assertEqual(report["phase"], "packaged-ui")
        self.assertTrue((self.qa / "source-ui/ui-smoke.json").exists())
        self.assertTrue((self.qa / "packaged-ui/native-run.log").exists())

    def test_source_mutation_after_first_run_blocks_the_packaged_run(self):
        def native(executable, output):
            result = self.accept(executable, output)
            self.source.write_bytes(b"changed Cargo executable")
            return result
        with patch("accept_ui.accept", side_effect=native) as execute:
            with self.assertRaisesRegex(ValueError, "Cargo executable"):
                self.run_gate()
        self.assertEqual(execute.call_count, 1)

    def test_packaged_mutation_after_its_run_is_not_a_current_approval(self):
        def native(executable, output):
            result = self.accept(executable, output)
            # Windows can spell the same file through long and 8.3 paths.
            if Path(executable).samefile(self.packaged):
                self.packaged.write_bytes(b"changed post-icon bytes")
            return result
        with patch("accept_ui.accept", side_effect=native):
            with self.assertRaisesRegex(ValueError, "Packaged executable changed"):
                self.run_gate()
        self.assertFalse(json.loads((self.qa / "ui-acceptance.json").read_text())["passed"])

    def test_noncanonical_runtime_is_rejected_before_any_gui(self):
        manifest = self.packaged.parent / "models/manifest.json"
        manifest.write_text(json.dumps({"assets": []}))
        with patch("accept_ui.accept") as native:
            with self.assertRaisesRegex(ValueError, "canonical"):
                self.run_gate()
        native.assert_not_called()

    def test_packaged_mutation_fixture_follows_physical_identity_through_an_alias(self):
        import os
        alias = self.packaged.with_name("Packaged-alias.exe")
        try:
            os.link(self.packaged, alias)
        except OSError as error:
            self.skipTest(f"Filesystem cannot create a local hardlink fixture: {error}")
        self.assertNotEqual(alias.resolve(), self.packaged.resolve())
        self.assertTrue(alias.samefile(self.packaged))
        def native(executable, output):
            result = self.accept(executable, output)
            if Path(executable).samefile(self.packaged):
                self.packaged.write_bytes(b"changed via physically identical alias")
            return result
        with patch("accept_ui.accept", side_effect=native):
            with self.assertRaisesRegex(ValueError, "Packaged executable changed"):
                package.run_live_ui_acceptance(self.source,digest(self.source),alias,self.qa,"4.1.14")
        self.assertEqual(self.packaged.read_bytes(), b"changed via physically identical alias")
        self.assertFalse(json.loads((self.qa / "ui-acceptance.json").read_text())["passed"])

    def test_post_icon_identity_is_not_replaced_by_arbitrary_staging_bytes(self):
        expected = digest(self.packaged)
        self.packaged.write_bytes(b"changed before live acceptance")
        with patch("accept_ui.accept") as native:
            with self.assertRaisesRegex(ValueError,"post-icon build identity"):
                package.run_live_ui_acceptance(self.source,digest(self.source),self.packaged,self.qa,"4.1.14",expected)
        native.assert_not_called()

    def test_one_build_uses_cargo_artifact_report_and_persists_its_identity(self):
        calls = []
        def build(command, **kwargs):
            calls.append(command)
            output = Path(command[command.index("-ArtifactReport") + 1])
            output.write_text(json.dumps({"path": str(self.source), "sha256": digest(self.source)}), encoding="utf-8-sig")
        with patch.object(package.subprocess, "run", side_effect=build):
            executable, sha = package.build_release_artifact(self.root / "cargo", self.qa)
        self.assertEqual(len(calls), 1)
        self.assertIn("-ReleaseOnly", calls[0])
        self.assertEqual(executable, self.source)
        self.assertEqual(sha, digest(self.source))
        self.assertEqual(json.loads((self.qa / "build-artifact.json").read_text(encoding="utf-8-sig"))["sha256"], sha)

    def mesa_driver(self):
        from copy import deepcopy
        import windows_test_gl as gl
        from test_windows_test_gl import fake_pe
        spec = deepcopy(gl.manifest())
        spec["licenses"] = []
        driver = self.root / "evidence/.mesa-test-driver"
        driver.mkdir(exist_ok=True)
        for file in spec["files"]:
            data = fake_pe(file["name"])
            (driver / file["name"]).write_bytes(data)
            file.update(size=len(data), sha256=hashlib.sha256(data).hexdigest())
        mock = patch.object(gl, "manifest", return_value=spec)
        mock.start(); self.addCleanup(mock.stop)
        return driver

    def mesa_accept(self, executable, output, **kwargs):
        import windows_test_gl as gl
        self.assertEqual(kwargs, {"test_renderer": True})
        gl.verify_driver(Path(executable).parent, runtime=True)
        result = self.accept(executable, output)
        # Orchestration fixture only; this is not proof of a native renderer.
        (output / "renderer.json").write_text(json.dumps({"synthetic_orchestration_fixture": True}))
        return result

    def run_mesa_gate(self, driver, qa=None):
        return package.run_live_ui_acceptance(self.source, digest(self.source), self.packaged, qa or self.qa, "4.1.14", test_renderer_directory=driver)

    def test_explicit_mesa_uses_two_private_copies_without_product_or_qa_dlls(self):
        driver = self.mesa_driver()
        original_source, original_packaged = self.source.read_bytes(), self.packaged.read_bytes()
        with patch("accept_ui.accept", side_effect=self.mesa_accept) as native:
            result = self.run_mesa_gate(driver)
        self.assertEqual(native.call_count, 2)
        self.assertEqual(len({p.parent for p in self.calls}), 2)
        for copy, original in zip(self.calls, (self.source, self.packaged)):
            self.assertNotEqual(copy, original.resolve())
            self.assertEqual(copy.read_bytes(), original.read_bytes())
            private_directory = copy.parent.resolve()
            self.assertTrue(private_directory.parent.samefile(self.root / "evidence"))
            self.assertFalse(private_directory.is_relative_to(self.qa.resolve()))
            self.assertFalse(private_directory.is_relative_to((self.root / "target").resolve()))
            self.assertFalse(private_directory.is_relative_to((self.root / "release").resolve()))
        self.assertEqual(self.source.read_bytes(), original_source)
        self.assertEqual(self.packaged.read_bytes(), original_packaged)
        package.assert_no_test_renderer(self.packaged.parent)
        self.assertFalse(any(p.suffix.lower() in {".dll", ".exe", ".onnx"} for p in self.qa.rglob("*")))
        self.assertTrue(result["passed"])
        self.assertTrue(result["test_renderer_enabled"])
        self.assertEqual(result["source_copy"]["original_sha256"], digest(self.source))
        self.assertEqual(result["packaged_copy"]["original_sha256"], digest(self.packaged))
        self.assertEqual(len(result["renderer_probes"]), 2)

    def test_mesa_mode_rechecks_both_copies_originals_and_renderer_after_gui(self):
        driver = self.mesa_driver()
        source_before, packaged_before = self.source.read_bytes(), self.packaged.read_bytes()
        driver_before = (driver / "opengl32.dll").read_bytes()
        for mode in ("source-copy", "packaged-copy", "source-original", "packaged-original", "renderer-copy", "renderer-source", "asset-copy", "asset-original"):
            with self.subTest(mode=mode):
                self.source.write_bytes(source_before); self.packaged.write_bytes(packaged_before)
                (driver / "opengl32.dll").write_bytes(driver_before)
                model = self.packaged.parent / "models/onnxruntime.dll"
                model.write_bytes(b"canonical Windows runtime fixture")
                self.calls = []
                qa = self.qa.with_name(mode); qa.mkdir()
                def native(executable, output, **kwargs):
                    result = self.mesa_accept(executable, output, **kwargs)
                    if len(self.calls) == 2:
                        targets = {"source-copy": self.calls[0], "packaged-copy": self.calls[1],
                                   "source-original": self.source, "packaged-original": self.packaged,
                                   "renderer-copy": self.calls[0].parent / "opengl32.dll",
                                   "renderer-source": driver / "opengl32.dll",
                                   "asset-copy": self.calls[1].parent / "models/onnxruntime.dll",
                                   "asset-original": model}
                        targets[mode].write_bytes(b"mutation must never be accepted")
                    return result
                with patch("accept_ui.accept", side_effect=native), self.assertRaises((ValueError, RuntimeError)):
                    self.run_mesa_gate(driver, qa)
                self.assertFalse(json.loads((qa / "ui-acceptance.json").read_text())["passed"])

    def test_mesa_second_gui_failure_still_blocks_sha_and_publication(self):
        driver = self.mesa_driver()
        def native(executable, output, **kwargs):
            if self.calls:
                raise RuntimeError("real second invocation boundary failed")
            return self.mesa_accept(executable, output, **kwargs)
        final = self.packaged.parent.with_name("HMI_Migration_Tool_4.1.14_Windows_x64")
        with patch("accept_ui.accept", side_effect=native), patch.object(package, "publish_package") as publish:
            with self.assertRaisesRegex(RuntimeError, "second invocation"):
                package.finalize_package(self.packaged.parent, final, "4.1.14", ui_acceptance=lambda: self.run_mesa_gate(driver))
        publish.assert_not_called()
        self.assertFalse((self.packaged.parent / "SHA256SUMS.txt").exists())

    def test_test_renderer_contamination_in_product_or_qa_is_rejected(self):
        file = self.packaged.parent / "opengl32.dll"
        file.write_bytes(b"must not ship")
        with patch("accept_ui.accept") as native, self.assertRaisesRegex(ValueError, "product payload"):
            self.run_gate()
        native.assert_not_called()
        file.unlink()
        driver = self.mesa_driver()
        def native(executable, output, **kwargs):
            result = self.mesa_accept(executable, output, **kwargs)
            (output / "opengl32.dll").write_bytes(b"must not enter QA")
            return result
        with patch("accept_ui.accept", side_effect=native), self.assertRaisesRegex(ValueError, "UI evidence"):
            self.run_mesa_gate(driver)
        self.assertFalse(json.loads((self.qa / "ui-acceptance.json").read_text())["passed"])

    def test_preflight_is_copied_as_text_before_single_build_without_precreating_qa(self):
        import windows_test_gl as gl
        driver = self.mesa_driver()
        preflight = self.root / "evidence/windows-opengl-test.json"
        proof = {**gl.verify_driver(driver), "passed": True, "native_execution": True,
                 "version": "4.5 Mesa 26.3.3", "vendor": "Mesa", "renderer": "llvmpipe"}
        preflight.write_text(json.dumps(proof))
        preflight.with_suffix(".log").write_text("Synthetic preflight metadata boundary")
        qa = self.qa.with_name("windows-ui-new")
        self.assertFalse(qa.exists())
        with patch.object(package, "package_version", return_value="4.1.14"), patch.object(package, "build_release_artifact", side_effect=RuntimeError("stop at build boundary")) as build:
            with self.assertRaisesRegex(RuntimeError, "build boundary"):
                package.main(run_ui_acceptance=True, qa_directory=qa, test_renderer_directory=driver, renderer_preflight=preflight)
        self.assertEqual(build.call_count, 1)
        self.assertEqual((qa / "preflight-renderer.json").read_bytes(), preflight.read_bytes())
        self.assertEqual((qa / "preflight-renderer.log").read_bytes(), preflight.with_suffix(".log").read_bytes())
        self.assertFalse(any(p.suffix.lower() == ".dll" for p in qa.rglob("*")))

    def test_evidence_is_new_and_cannot_escape_the_checkout(self):
        with self.assertRaises(FileExistsError):
            package.create_ui_evidence_directory("4.1.14", self.qa)
        with self.assertRaises(ValueError):
            package.create_ui_evidence_directory("4.1.14", self.root / "outside")


if __name__ == "__main__":
    unittest.main()
