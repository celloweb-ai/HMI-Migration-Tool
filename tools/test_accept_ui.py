"""Exercise native invocation boundaries with mocks; never claim Windows rendering."""
import hashlib
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import accept_ui


class AcceptUiTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory(); self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        (self.root / "Cargo.toml").write_text('[package]\nversion="test"\n')
        self.runtime = self.root / "evidence/.source-ui-runtime-test"
        self.runtime.mkdir(parents=True)
        self.exe = self.runtime / "app.exe"; self.exe.write_bytes(b"original synthetic executable")
        self.output = self.root / "evidence/windows-ui-test/source-ui"
        mock = patch.object(accept_ui, "ROOT", self.root)
        mock.start(); self.addCleanup(mock.stop)

    def fake_native(self, command, **kwargs):
        self.command, self.options = command, kwargs
        (Path(command[-1]) / "ui-smoke.json").write_text("{}")

    def test_explicit_renderer_probes_then_runs_with_real_driver_selection_only(self):
        import windows_test_gl as gl
        with patch.object(gl, "verify_driver") as verify, patch.object(gl, "probe") as probe, patch.object(accept_ui.subprocess, "run", side_effect=self.fake_native) as native, patch.object(accept_ui, "validate_ui_evidence", return_value={"synthetic": True}):
            accept_ui.accept(self.exe, self.output, test_renderer=True)
        self.assertEqual(probe.call_count, 1)
        self.assertEqual(verify.call_count, 2)
        self.assertEqual(native.call_count, 1)
        self.assertEqual(self.command[0], str(self.exe.resolve()))
        self.assertEqual(self.options["env"]["GALLIUM_DRIVER"], "llvmpipe")
        self.assertEqual(self.options["env"]["LIBGL_ALWAYS_SOFTWARE"], "true")
        self.assertFalse(any(name in self.options["env"] for name in gl.FORBIDDEN_OVERRIDES))
        self.assertTrue(self.output.is_dir())
        self.assertEqual(self.exe.read_bytes(), b"original synthetic executable")

    def test_probe_failure_cannot_run_or_publish_native_gui(self):
        import windows_test_gl as gl
        with patch.object(gl, "verify_driver"), patch.object(gl, "probe", side_effect=RuntimeError("real probe boundary failed")), patch.object(accept_ui.subprocess, "run") as native:
            with self.assertRaisesRegex(RuntimeError, "probe boundary"):
                accept_ui.accept(self.exe, self.output, test_renderer=True)
        native.assert_not_called()
        self.assertFalse(self.output.exists())
        self.assertEqual(len(list(self.output.parent.glob(".ui-acceptance-*"))), 1)

    def test_default_has_no_driver_selection_and_mutated_executable_is_rejected(self):
        def native(command, **kwargs):
            self.fake_native(command, **kwargs)
            self.exe.write_bytes(b"changed after invocation")
        with patch.object(accept_ui.subprocess, "run", side_effect=native), patch.object(accept_ui, "validate_ui_evidence", return_value={}):
            with self.assertRaisesRegex(ValueError, "Executable changed"):
                accept_ui.accept(self.exe, self.output)
        self.assertNotIn("env", self.options)
        self.assertFalse(self.output.exists())

    def test_explicit_renderer_refuses_product_and_target_executables(self):
        for relative in ("release/package/app.exe", "target/release/app.exe", "evidence/source-ui/app.exe"):
            exe = self.root / relative; exe.parent.mkdir(parents=True, exist_ok=True); exe.write_bytes(b"original")
            with self.subTest(relative=relative), patch.object(accept_ui.subprocess, "run") as native:
                with self.assertRaisesRegex(ValueError, "private UI runtime"):
                    accept_ui.accept(exe, self.output, test_renderer=True)
                native.assert_not_called()


if __name__ == "__main__":
    unittest.main()
