"""Embed the original multi-resolution ICO into a packaged Windows executable.

Uses the Windows SDK resource APIs through Python's standard library; no runtime
dependency or compiler resource tool is required on the destination computer.
"""
import ctypes
from ctypes import wintypes
from pathlib import Path
import struct


def icon_resources(path: Path):
    data = path.read_bytes()
    reserved, kind, count = struct.unpack_from("<HHH", data)
    if reserved != 0 or kind != 1 or not 1 <= count <= 256:
        raise ValueError("Invalid ICO header")
    group = bytearray(struct.pack("<HHH", 0, 1, count))
    images = []
    for index in range(count):
        width, height, colors, reserved, planes, depth, length, offset = struct.unpack_from(
            "<BBBBHHII", data, 6 + index * 16
        )
        if offset < 6 + count * 16 or offset + length > len(data) or not length:
            raise ValueError("Invalid ICO image bounds")
        resource_id = index + 1
        images.append((resource_id, data[offset:offset + length]))
        group.extend(struct.pack("<BBBBHHIH", width, height, colors, reserved,
                                 planes, depth, length, resource_id))
    return bytes(group), images


def embed_icon(executable: Path, icon: Path):
    group, images = icon_resources(icon)
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    begin = kernel.BeginUpdateResourceW
    begin.argtypes = [wintypes.LPCWSTR, wintypes.BOOL]
    begin.restype = wintypes.HANDLE
    update = kernel.UpdateResourceW
    update.argtypes = [wintypes.HANDLE, ctypes.c_void_p, ctypes.c_void_p,
                       wintypes.WORD, ctypes.c_void_p, wintypes.DWORD]
    update.restype = wintypes.BOOL
    end = kernel.EndUpdateResourceW
    end.argtypes = [wintypes.HANDLE, wintypes.BOOL]
    end.restype = wintypes.BOOL
    handle = begin(str(executable.resolve()), False)
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        for kind, resource_id, payload in [(3, i, b) for i, b in images] + [(14, 1, group)]:
            buffer = ctypes.create_string_buffer(payload)
            if not update(handle, kind, resource_id, 0, buffer, len(payload)):
                raise ctypes.WinError(ctypes.get_last_error())
    except BaseException:
        end(handle, True)
        raise
    if not end(handle, False):
        raise ctypes.WinError(ctypes.get_last_error())
