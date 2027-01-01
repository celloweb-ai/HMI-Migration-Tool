"""Pinned, private Windows llvmpipe test infrastructure. Never deploys system DLLs."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tempfile
import urllib.request

TOOLS = Path(__file__).resolve().parent
MANIFEST = TOOLS / "windows-test-gl.json"
DRIVER_NAMES = frozenset(("opengl32.dll", "libgallium_wgl.dll"))
FORBIDDEN_OVERRIDES = ("MESA_GL_VERSION_OVERRIDE", "MESA_GLES_VERSION_OVERRIDE", "MESA_GLSL_VERSION_OVERRIDE")


def sha256(path):
    with Path(path).open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def manifest():
    return json.loads(MANIFEST.read_text(encoding="utf-8"))


def checked_file(path, spec, *, pe=True):
    path = Path(path)
    if path.is_symlink() or not path.is_file() or path.stat().st_size != spec["size"] or sha256(path) != spec["sha256"]:
        raise ValueError("Test renderer file differs from pinned manifest: " + path.name)
    if pe:
        with path.open("rb") as stream:
            header = stream.read(64)
            if len(header) != 64 or header[:2] != b"MZ":
                raise ValueError("Test renderer is not a PE DLL")
            stream.seek(struct.unpack_from("<I", header, 60)[0])
            signature = stream.read(6)
        if signature != b"PE\0\0\x64\x86":
            raise ValueError("Test renderer must be Windows x64")


def verify_driver(directory, *, runtime=False):
    directory = Path(directory).resolve(strict=True)
    data = manifest()
    dlls = [p for p in directory.rglob("*") if p.suffix.lower() == ".dll"]
    if not runtime and (len(dlls) != 2 or {p.name.lower() for p in dlls} != DRIVER_NAMES or any(p.parent != directory for p in dlls)):
        raise ValueError("Test renderer must contain exactly the two pinned DLLs")
    for spec in data["files"]:
        checked_file(directory / spec["name"], spec)
    licenses = directory / (".mesa-test-licenses" if runtime else "licenses")
    for spec in data["licenses"]:
        notice = licenses / Path(spec["path"]).name
        if notice.is_symlink() or not notice.is_file() or sha256(notice) != spec["sha256"]:
            raise ValueError("Test renderer license differs from pinned manifest")
    return {"provider": data["provider"], "release": data["release"], "release_url": data["release_url"],
            "manifest_sha256": sha256(MANIFEST), "archive": data["archive"],
            "files": {s["name"]: s["sha256"] for s in data["files"]},
            "licenses": data["licenses"]}


def renderer_environment(base=None):
    environment = dict(os.environ if base is None else base)
    if any(name.upper() in FORBIDDEN_OVERRIDES for name in environment):
        raise ValueError("OpenGL version overrides are forbidden during real renderer acceptance")
    environment.update(manifest()["environment"])
    return environment


def provision(destination, *, archive=None, seven_zip=None):
    """Hash the archive before invoking 7z; stream only named DLL members to new files."""
    destination = Path(destination).resolve()
    if destination.exists():
        raise ValueError("Test driver destination must be new")
    data = manifest()
    destination.parent.mkdir(parents=True, exist_ok=True)
    seven_zip = seven_zip or shutil.which("7z") or shutil.which("7zz")
    if not seven_zip:
        raise RuntimeError("7-Zip is required to extract the pinned Mesa release")
    with tempfile.TemporaryDirectory(prefix=".mesa-download-", dir=destination.parent) as temporary:
        temporary = Path(temporary)
        source = Path(archive).resolve(strict=True) if archive else temporary / "mesa.7z"
        if archive is None:
            with urllib.request.urlopen(data["archive"]["url"], timeout=60) as response, source.open("wb") as output:
                count = 0
                while block := response.read(1024 * 1024):
                    count += len(block)
                    if count > data["archive"]["size"]:
                        raise ValueError("Mesa download exceeded pinned size")
                    output.write(block)
        checked_file(source, data["archive"], pe=False)
        staging = temporary / "driver"
        staging.mkdir()
        for spec in data["files"]:
            target = staging / spec["name"]
            # No archive paths are extracted: stdout goes to our exact, new file.
            with target.open("wb") as output:
                subprocess.run([str(seven_zip), "e", "-so", str(source), spec["member"]],
                               stdout=output, stderr=subprocess.PIPE, check=True, timeout=120)
            checked_file(target, spec)
        licenses = staging / "licenses"
        licenses.mkdir()
        for spec in data["licenses"]:
            original = TOOLS / spec["path"]
            if sha256(original) != spec["sha256"]:
                raise ValueError("Test renderer notice changed: " + original.name)
            shutil.copyfile(original, licenses / original.name)
        proof = verify_driver(staging)
        (staging / "renderer.json").write_text(json.dumps(proof, indent=2), encoding="utf-8")
        staging.rename(destination)
    return proof


def stage_driver(driver, runtime):
    """Only a newly staged private runtime may receive the verified driver."""
    proof = verify_driver(driver)
    runtime = Path(runtime).resolve(strict=True)
    for target in [*(runtime / spec["name"] for spec in manifest()["files"]), runtime / ".mesa-test-licenses"]:
        if target.exists() or target.is_symlink():
            raise ValueError("Refusing to replace a runtime driver: " + target.name)
    for spec in manifest()["files"]:
        target = runtime / spec["name"]
        shutil.copyfile(Path(driver) / spec["name"], target)
        checked_file(target, spec)
    notices = runtime / ".mesa-test-licenses"
    notices.mkdir()
    for spec in manifest()["licenses"]:
        name = Path(spec["path"]).name
        shutil.copyfile(Path(driver) / "licenses" / name, notices / name)
    verify_driver(driver)
    verify_driver(runtime, runtime=True)
    return {**proof, "runtime_path": str(runtime), "environment": manifest()["environment"]}


def check_renderer_strings(result):
    match = re.match(r"^(\d+)\.(\d+)(?:\D|$)", result.get("version", ""))
    if not match or tuple(map(int, match.groups())) < tuple(manifest()["minimum_opengl"]):
        raise ValueError("The actual OpenGL context is below OpenGL 2.0")
    if "mesa" not in (result.get("vendor", "") + " " + result.get("version", "")).lower() or "llvmpipe" not in result.get("renderer", "").lower():
        raise ValueError("The actual renderer is not Mesa llvmpipe")
    return result


def native_probe(driver, *, runtime=False):
    """Create a real WGL context using the verified private DLL, without a compiler."""
    if os.name != "nt" or struct.calcsize("P") != 8:
        raise RuntimeError("The native renderer probe requires Windows x64 Python")
    import ctypes as c
    from ctypes import wintypes as w
    renderer_environment()  # Never permit a spoofed version in this process.
    proof = verify_driver(driver, runtime=runtime)
    driver = Path(driver).resolve(strict=True)
    user = c.WinDLL("user32", use_last_error=True)
    kernel = c.WinDLL("kernel32", use_last_error=True)
    class PFD(c.Structure):
        _fields_ = [("nSize", w.WORD), ("nVersion", w.WORD), ("dwFlags", w.DWORD),
                    *[(name, c.c_ubyte) for name in ("iPixelType", "cColorBits", "cRedBits", "cRedShift", "cGreenBits", "cGreenShift", "cBlueBits", "cBlueShift", "cAlphaBits", "cAlphaShift", "cAccumBits", "cAccumRedBits", "cAccumGreenBits", "cAccumBlueBits", "cAccumAlphaBits", "cDepthBits", "cStencilBits", "cAuxBuffers", "iLayerType", "bReserved")],
                    ("dwLayerMask", w.DWORD), ("dwVisibleMask", w.DWORD), ("dwDamageMask", w.DWORD)]
    user.CreateWindowExW.argtypes = [w.DWORD, w.LPCWSTR, w.LPCWSTR, w.DWORD, c.c_int, c.c_int, c.c_int, c.c_int, w.HWND, w.HMENU, w.HINSTANCE, c.c_void_p]
    user.CreateWindowExW.restype = w.HWND
    user.GetDC.argtypes = [w.HWND]; user.GetDC.restype = w.HDC
    user.ReleaseDC.argtypes = [w.HWND, w.HDC]
    user.DestroyWindow.argtypes = [w.HWND]
    kernel.GetModuleHandleW.argtypes = [w.LPCWSTR]; kernel.GetModuleHandleW.restype = w.HMODULE
    kernel.GetModuleFileNameW.argtypes = [w.HMODULE, w.LPWSTR, w.DWORD]; kernel.GetModuleFileNameW.restype = w.DWORD
    hwnd = user.CreateWindowExW(0, "STATIC", "HMI Mesa native probe", 0x80000000, 0, 0, 32, 32, None, None, None, None)
    if not hwnd:
        raise c.WinError(c.get_last_error())
    dc, context, gl = None, None, None
    with os.add_dll_directory(str(driver)):
        try:
            # Absolute DLL path + altered search path, never a system replacement.
            gl = c.WinDLL(str(driver / "opengl32.dll"), winmode=0x00000008, use_last_error=True)
            gl.wglChoosePixelFormat.argtypes = [w.HDC, c.POINTER(PFD)]; gl.wglChoosePixelFormat.restype = c.c_int
            gl.wglSetPixelFormat.argtypes = [w.HDC, c.c_int, c.POINTER(PFD)]; gl.wglSetPixelFormat.restype = w.BOOL
            gl.wglCreateContext.argtypes = [w.HDC]; gl.wglCreateContext.restype = w.HANDLE
            gl.wglMakeCurrent.argtypes = [w.HDC, w.HANDLE]; gl.wglMakeCurrent.restype = w.BOOL
            gl.wglDeleteContext.argtypes = [w.HANDLE]; gl.wglDeleteContext.restype = w.BOOL
            gl.glGetString.argtypes = [c.c_uint]; gl.glGetString.restype = c.c_char_p
            dc = user.GetDC(hwnd)
            if not dc:
                raise c.WinError(c.get_last_error())
            pfd = PFD(); pfd.nSize = c.sizeof(PFD); pfd.nVersion = 1
            pfd.dwFlags = 0x00000004 | 0x00000020 | 0x00000001
            pfd.cColorBits = 32; pfd.cDepthBits = 24; pfd.cStencilBits = 8
            pixel = gl.wglChoosePixelFormat(dc, c.byref(pfd))
            if not pixel or not gl.wglSetPixelFormat(dc, pixel, c.byref(pfd)):
                raise c.WinError(c.get_last_error())
            context = gl.wglCreateContext(dc)
            if not context or not gl.wglMakeCurrent(dc, context):
                raise c.WinError(c.get_last_error())
            result = {name: (gl.glGetString(enum) or b"").decode("ascii", errors="strict")
                      for name, enum in (("vendor", 0x1F00), ("renderer", 0x1F01), ("version", 0x1F02))}
            path = c.create_unicode_buffer(32768)
            if not kernel.GetModuleFileNameW(gl._handle, path, len(path)) or not Path(path.value).samefile(driver / "opengl32.dll"):
                raise ValueError("WGL probe did not load the pinned private OpenGL DLL")
            result["loaded_opengl_path"] = path.value
            gallium = kernel.GetModuleHandleW("libgallium_wgl.dll")
            if not gallium or not kernel.GetModuleFileNameW(gallium, path, len(path)) or not Path(path.value).samefile(driver / "libgallium_wgl.dll"):
                raise ValueError("WGL probe did not load the pinned private Gallium DLL")
            result["loaded_gallium_path"] = path.value
            check_renderer_strings(result)
            verify_driver(driver, runtime=runtime)
            return {"passed": True, "native_execution": True, **proof, **result}
        finally:
            if gl is not None and context:
                gl.wglMakeCurrent(None, None); gl.wglDeleteContext(context)
            if dc:
                user.ReleaseDC(hwnd, dc)
            user.DestroyWindow(hwnd)


def probe(driver, output, *, runtime=False):
    """Isolate DLL loading in a short-lived native Python process, record every failure."""
    output = Path(output).resolve()
    if output.exists():
        raise ValueError("Native renderer evidence must be new")
    output.parent.mkdir(parents=True, exist_ok=True)
    command = [sys.executable, str(Path(__file__).resolve()), "native", "--driver", str(Path(driver).resolve()), "--output", str(output)]
    if runtime:
        command.append("--runtime")
    log_path = output.with_suffix(".log")
    if log_path.exists():
        raise ValueError("Native renderer log must be new")
    try:
        with log_path.open("w", encoding="utf-8") as log:
            subprocess.run(command, env=renderer_environment(), stdout=log, stderr=subprocess.STDOUT, check=True, timeout=60)
    except BaseException as error:
        if not output.exists():
            output.write_text(json.dumps({"passed": False, "native_execution": False, "error_type": type(error).__name__, "error": str(error)}, indent=2), encoding="utf-8")
        raise
    report = json.loads(output.read_text(encoding="utf-8"))
    if report.get("passed") is not True or report.get("native_execution") is not True:
        raise ValueError("Native renderer probe failed")
    check_renderer_strings(report)
    return report


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    provision_parser = sub.add_parser("provision")
    provision_parser.add_argument("--destination", type=Path, required=True)
    provision_parser.add_argument("--archive", type=Path)
    provision_parser.add_argument("--seven-zip", type=Path)
    for action in ("probe", "native"):
        p = sub.add_parser(action)
        p.add_argument("--driver", type=Path, required=True)
        p.add_argument("--output", type=Path, required=True)
        p.add_argument("--runtime", action="store_true", help="Verify renderer adjacent to canonical application assets")
    args = parser.parse_args()
    if args.action == "provision":
        print(json.dumps(provision(args.destination, archive=args.archive, seven_zip=args.seven_zip), indent=2))
    elif args.action == "probe":
        probe(args.driver, args.output, runtime=args.runtime)
        print(args.output)
    else:
        if args.output.exists():
            raise ValueError("Native renderer evidence must be new")
        try:
            report = native_probe(args.driver, runtime=args.runtime)
        except BaseException as error:
            args.output.write_text(json.dumps({"passed": False, "native_execution": os.name == "nt" and struct.calcsize("P") == 8, "driver_path": str(args.driver.resolve()), "manifest_sha256": sha256(MANIFEST), "error_type": type(error).__name__, "error": str(error)}, indent=2), encoding="utf-8")
            raise
        args.output.write_text(json.dumps(report, indent=2), encoding="utf-8")


if __name__ == "__main__":
    main()
