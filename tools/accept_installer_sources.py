"""Exercise MSI source names and shortcut maintenance in a disposable CI runner.

The tiny managed executable is a fixture, not application acceptance evidence.
Its installers remain in RUNNER_TEMP and must never enter release/.
"""
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess
import sys
import tempfile

from installers import ROOT, NAME, build, executable


def main():
    if os.name != "nt" or os.environ.get("GITHUB_ACTIONS") != "true" or not os.environ.get("RUNNER_TEMP"):
        raise RuntimeError("Run only in a disposable Windows GitHub Actions runner")
    scratch = Path(tempfile.mkdtemp(prefix="installer-source-fixture-", dir=os.environ["RUNNER_TEMP"]))
    version = "0.0.1"
    payload = scratch / f"HMI_Migration_Tool_{version}_Windows_x64"
    payload.mkdir()
    proof = {"app": NAME, "version": version, "passed": True, "fixture": True}
    program = scratch / "Fixture.cs"
    # The stub supports only the acceptance protocol. It has no HMI functionality.
    program.write_text(
        "using System.IO; class Fixture { static int Main(string[] a) {"
        'if(a.Length!=2 || a[0]!="--self-test") return 2;'
        "Directory.CreateDirectory(a[1]);"
        'File.WriteAllText(Path.Combine(a[1],"self-test.json"),'
        + json.dumps(json.dumps(proof)) + "); return 0; }}",
        encoding="utf-8",
    )
    csc = Path(os.environ["WINDIR"]) / "Microsoft.NET/Framework64/v4.0.30319/csc.exe"
    subprocess.run([str(csc), "/nologo", "/target:exe", "/platform:x64",
                    "/out:" + str(payload / "HMI_Migration_Tool.exe"), str(program)],
                   check=True, creationflags=subprocess.CREATE_NO_WINDOW)
    shutil.copy2(ROOT / "assets/app-icon.ico", payload / "HMI_Migration_Tool.ico")
    (payload / "LICENSE").write_text("Temporary integration fixture; never distribute.\n", encoding="utf-8")
    (payload / "self-test.json").write_text(json.dumps(proof), encoding="utf-8")
    (payload / "SHA256SUMS.txt").write_text("".join(
        f"{hashlib.sha256(p.read_bytes()).hexdigest()}  {p.name}\n" for p in sorted(payload.iterdir())
    ), encoding="utf-8")
    print("Testing synthetic installer source/shortcut fixture, not the HMI application.", flush=True)
    build(payload, version, scratch, executable(ROOT / ".dev/installer-tools/wix/wix.exe"),
          executable(ROOT / ".dev/installer-tools/nsis/nsis-3.13/makensis.exe"), executable("7z"))
    # Use the same PowerShell host as the full acceptance workflow and retain
    # its diagnostics even when there is no attached console.
    result = subprocess.run([str(executable("pwsh")), "-NoProfile", "-File",
                             str(ROOT / "tools/test_installers.ps1"), "-PackageDirectory", str(payload)],
                            stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                            creationflags=subprocess.CREATE_NO_WINDOW)
    sys.stdout.buffer.write(result.stdout)
    sys.stdout.buffer.flush()
    result.check_returncode()
    print("MSI/Setup source-name, shortcut repair and uninstall fixture passed.", flush=True)


if __name__ == "__main__":
    main()
