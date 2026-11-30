"""Optional development compiler for the Rust Windows GNU host; never run by the app."""
from pathlib import Path
import hashlib
import io
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[1]
DEV = ROOT / ".dev"
DEST = DEV / "zig"
URL = "https://ziglang.org/download/0.15.2/zig-x86_64-windows-0.15.2.zip"
SHA256 = "3a0ed1e8799a2f8ce2a6e6290a9ff22e6906f8227865911fb7ddedc3cc14cb0c"
if not (DEST / "zig.exe").is_file():
    data = urllib.request.urlopen(URL, timeout=120).read()
    if hashlib.sha256(data).hexdigest() != SHA256:
        raise RuntimeError("Zig compiler checksum mismatch")
    DEV.mkdir(exist_ok=True)
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        for member in archive.infolist():
            relative = Path(member.filename)
            target = (DEV / relative).resolve()
            if not target.is_relative_to(DEV.resolve()) or relative.is_absolute():
                raise RuntimeError("Archive path outside development directory")
        archive.extractall(DEV)
    (DEV / "zig-x86_64-windows-0.15.2").rename(DEST)
(DEV / "zig-cc.cmd").write_text('@echo off\n"%~dp0zig\\zig.exe" cc %* -target x86_64-windows-gnu -fno-sanitize=undefined\n')
(DEV / "zig-ar.cmd").write_text('@echo off\n"%~dp0zig\\zig.exe" ar %*\n')
print(DEST)
