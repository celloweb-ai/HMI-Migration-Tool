"""Verify copied OCR/runtime bytes and wait for file metadata to settle."""
from pathlib import Path
import hashlib
import json
import os
import time

from asset_paths import relative_path


def signature(path):
    stat = path.stat()
    if os.name != 'nt':
        return stat.st_size, stat.st_mtime_ns, stat.st_ctime_ns
    import ctypes
    from ctypes import wintypes

    class Basic(ctypes.Structure):
        _fields_ = [('created', ctypes.c_longlong), ('accessed', ctypes.c_longlong),
                    ('written', ctypes.c_longlong), ('changed', ctypes.c_longlong),
                    ('attributes', wintypes.DWORD)]

    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    kernel.CreateFileW.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD,
                                   ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
    kernel.CreateFileW.restype = wintypes.HANDLE
    kernel.GetFileInformationByHandleEx.argtypes = [wintypes.HANDLE, ctypes.c_int,
                                                   ctypes.c_void_p, wintypes.DWORD]
    kernel.GetFileInformationByHandleEx.restype = wintypes.BOOL
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    handle = kernel.CreateFileW(str(path), 0x80, 7, None, 3, 0, None)
    if handle == wintypes.HANDLE(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        basic = Basic()
        if not kernel.GetFileInformationByHandleEx(handle, 0, ctypes.byref(basic), ctypes.sizeof(basic)):
            raise ctypes.WinError(ctypes.get_last_error())
        return stat.st_size, basic.written, basic.changed, basic.attributes
    finally:
        kernel.CloseHandle(handle)


def wait_for_assets(models, stable_seconds=5, timeout=90, interval=0.25):
    if not 0 < interval <= stable_seconds < timeout:
        raise ValueError('Invalid asset readiness interval')
    models = Path(models).resolve()
    assets = json.loads((models / 'manifest.json').read_text(encoding='utf-8'))['assets']
    if not assets:
        raise ValueError('Empty asset manifest')
    paths = [(models / relative_path(asset), asset['sha256']) for asset in assets]

    def verify():
        for path, digest in paths:
            if not path.resolve().is_relative_to(models):
                raise ValueError('Asset escaped staging directory')
            with path.open('rb') as stream:
                if hashlib.file_digest(stream, 'sha256').hexdigest() != digest:
                    raise ValueError(f'Staged asset changed: {path.name}')

    verify()
    started = stable_since = time.monotonic()
    previous = [signature(path) for path, _ in paths]
    while time.monotonic() - stable_since < stable_seconds:
        if time.monotonic() - started >= timeout:
            raise TimeoutError('Copied model metadata did not settle')
        time.sleep(interval)
        current = [signature(path) for path, _ in paths]
        if current != previous:
            stable_since = time.monotonic()
        previous = current
    verify()
    return {'passed': True, 'assets': len(paths), 'seconds': round(time.monotonic() - started, 2)}
