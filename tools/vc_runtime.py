"""Select the app-local x64 files imported by both bundled ORT runtimes."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess

FILES = ("vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll", "msvcp140_1.dll")
REDIST_LIST = "https://learn.microsoft.com/en-us/visualstudio/releases/2022/redistribution"


def locate():
    # Only the redistributable payload of the licensed VS installation.
    # Never use a copy from a developer's system directory or PATH.
    tool = Path(os.environ["ProgramFiles(x86)"]) / "Microsoft Visual Studio/Installer/vswhere.exe"
    # VS 2026 uses installation major 18. Only licensed VS 17/18 payloads
    # are candidates; Windows/System32, PATH and unrelated DLLs remain excluded.
    # Some VS 2022 workloads include the CRT but don't register the standalone
    # Redist component. Verify the actual files in each complete VS installation.
    result = subprocess.check_output([
        str(tool), "-products", "*", "-version", "[17.0,19.0)",
        "-property", "installationPath", "-utf8",
    ], encoding="utf-8").strip()
    for location in result.splitlines():
        root = Path(location.strip())
        if not root.is_absolute():
            continue
        try:
            return select_payload(root / "VC/Redist/MSVC")
        except FileNotFoundError:
            continue
    raise FileNotFoundError("Install a Visual Studio 2022 or 2026 C++ x64 redistributable component")


def select_payload(root):
    candidates = []
    for directory in root.glob("*/x64/Microsoft.VC*.CRT"):
        version = directory.parents[1].name
        if (all(s.isdigit() for s in version.split("."))
                and all((directory / name).is_file() for name in FILES)):
            candidates.append((tuple(map(int, version.split("."))), directory))
    if not candidates:
        raise FileNotFoundError("A complete MSVC x64 CRT payload is required")
    return max(candidates)[1]


def copy_runtime(destination):
    directory = locate()
    record = {
        "source": "Microsoft Visual Studio 2022 or 2026 / VC / Redist / MSVC",
        "release": directory.parents[1].name, "architecture": "x64", "set": directory.name,
        "license": "Microsoft Visual Studio license, Distributable Code",
        "redistribution_list": REDIST_LIST, "files": {},
    }
    for name in FILES:
        src = directory / name
        digest = hashlib.sha256(src.read_bytes()).hexdigest()
        verification = subprocess.check_output([
            "powershell.exe", "-NoProfile", "-NonInteractive", "-Command",
            # A parent PowerShell 7 session may expose incompatible Security modules.
            "$env:PSModulePath = $PSHOME + '\\Modules'; "
            "$ErrorActionPreference='Stop'; $s = Get-AuthenticodeSignature -LiteralPath $env:HMI_CRT_FILE; "
            "if ($s.Status -ne 'Valid' -or $s.SignerCertificate.Subject -notmatch 'O=Microsoft Corporation,') { exit 1 }; "
            "(Get-Item -LiteralPath $env:HMI_CRT_FILE).VersionInfo.FileVersion",
        ], env={**os.environ, "HMI_CRT_FILE": str(src)}, text=True).strip()
        shutil.copy2(src, destination / name)
        if not verification or hashlib.sha256((destination / name).read_bytes()).hexdigest() != digest:
            raise ValueError("Unverified MSVC runtime " + name)
        record["files"][name] = {"sha256": digest, "version": verification}
    (destination / "vc-runtime.json").write_text(json.dumps(record, indent=2), encoding="utf-8")
