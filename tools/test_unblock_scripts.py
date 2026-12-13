"""Portable helper inclusion and real Windows PowerShell 5.1 MOTW checks."""
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest

from package import ROOT, copy_unblock_scripts


def ps_literal(value):
    return "'" + str(value).replace("'", "''") + "'"


class UnblockPackageTest(unittest.TestCase):
    def test_packaging_copies_both_helpers_without_changing_their_contents(self):
        with tempfile.TemporaryDirectory(prefix="hmi-unblock-copy-") as temporary:
            destination = Path(temporary)
            copy_unblock_scripts(destination)
            self.assertEqual(
                {p.name for p in destination.iterdir()},
                {"Desbloquear.ps1", "Desbloquear.cmd"},
            )
            for filename in ("Desbloquear.ps1", "Desbloquear.cmd"):
                self.assertEqual(
                    (destination / filename).read_bytes(),
                    (ROOT / "tools" / filename).read_bytes(),
                )
            # Windows PowerShell 5.1 needs a BOM for Portuguese UTF-8 text.
            self.assertTrue((destination / "Desbloquear.ps1").read_bytes().startswith(b"\xef\xbb\xbf"))


@unittest.skipUnless(os.name == "nt" and shutil.which("powershell.exe"), "Requires Windows PowerShell")
class UnblockWindowsTest(unittest.TestCase):
    def setUp(self):
        self.temporary = tempfile.TemporaryDirectory(prefix="hmi-unblock-")
        self.addCleanup(self.temporary.cleanup)
        self.root = Path(self.temporary.name)
        self.package = self.root / "pacote com espaços [teste]"
        self.package.mkdir()
        copy_unblock_scripts(self.package)

    def run_ps(self, command=None, script=None):
        arguments = ["powershell.exe", "-NoProfile", "-ExecutionPolicy", "Bypass"]
        arguments += ["-File", str(script)] if script else ["-Command", command]
        return subprocess.run(
            arguments, cwd=self.root, capture_output=True, text=True,
            encoding="utf-8", errors="replace", timeout=30,
            creationflags=subprocess.CREATE_NO_WINDOW,
        )

    def mark_downloaded(self, path):
        result = self.run_ps(
            f'Set-Content -LiteralPath {ps_literal(path)} -Stream Zone.Identifier '
            '-Value "[ZoneTransfer]`nZoneId=3" -ErrorAction Stop; '
            f'Get-Item -LiteralPath {ps_literal(path)} -Stream Zone.Identifier -ErrorAction Stop | Out-Null'
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def assert_unblocked(self, path):
        result = self.run_ps(
            f'if (Get-Item -LiteralPath {ps_literal(path)} -Stream Zone.Identifier '
            '-ErrorAction SilentlyContinue) { exit 1 }; exit 0'
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_removes_real_motw_recursively_and_can_be_run_twice(self):
        nested = self.package / "models [local]"
        nested.mkdir()
        payload = nested / "arquivo [1].dll"
        payload.write_bytes(b"unchanged fixture")
        script = self.package / "Desbloquear.ps1"
        outside = self.root / "fora-do-pacote.txt"
        outside.write_bytes(b"outside")
        for path in (payload, script, outside):
            self.mark_downloaded(path)
        for _ in range(2):
            result = self.run_ps(script=script)
            self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
            self.assertIn("Falhas: 0", result.stdout)
            self.assert_unblocked(payload)
            self.assert_unblocked(script)
            self.assertEqual(payload.read_bytes(), b"unchanged fixture")
        result = self.run_ps(
            f'Get-Item -LiteralPath {ps_literal(outside)} -Stream Zone.Identifier -ErrorAction Stop | Out-Null'
        )
        self.assertEqual(result.returncode, 0, "A file outside the package was unblocked")

    def test_cmd_uses_its_own_directory_and_preserves_the_exit_code(self):
        for exit_code in (0, 7):
            with self.subTest(exit_code=exit_code):
                (self.package / "Desbloquear.ps1").write_text(
                    f"exit {exit_code}\n", encoding="utf-8-sig",
                )
                result = subprocess.run(
                    ["cmd.exe", "/d", "/c", str(self.package / "Desbloquear.cmd")],
                    cwd=self.root, input="\n", capture_output=True, text=True,
                    encoding="utf-8", errors="replace", timeout=30,
                    creationflags=subprocess.CREATE_NO_WINDOW,
                )
                self.assertEqual(result.returncode, exit_code, result.stdout + result.stderr)

    def test_file_failure_is_reported_and_later_files_are_still_processed(self):
        failed = self.package / "01-falha.txt"
        later = self.package / "02-sucesso.txt"
        for path in (failed, later):
            path.write_bytes(b"fixture")
            self.mark_downloaded(path)
        marker = self.root / "processed.txt"
        harness = self.root / "simulate-one-error.ps1"
        harness.write_text(
            "function Unblock-File {\n"
            "    [CmdletBinding()]\n"
            "    param([Parameter(ValueFromPipeline = $true)] $InputObject)\n"
            "    process {\n"
            "        if ($InputObject.Name -eq '01-falha.txt') { throw 'Falha simulada por arquivo' }\n"
            f"        Add-Content -LiteralPath {ps_literal(marker)} -Value $InputObject.Name\n"
            "        Microsoft.PowerShell.Utility\\Unblock-File -LiteralPath $InputObject.FullName -ErrorAction Stop\n"
            "    }\n"
            "}\n"
            f"& {ps_literal(self.package / 'Desbloquear.ps1')}\n"
            "exit $LASTEXITCODE\n",
            encoding="utf-8-sig",
        )
        result = self.run_ps(script=harness)
        self.assertNotEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertIn("01-falha.txt", result.stdout)
        self.assertIn("Falhas: 1", result.stdout)
        self.assertIn("02-sucesso.txt", marker.read_text())
        self.assert_unblocked(later)


if __name__ == "__main__":
    unittest.main()
