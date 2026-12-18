"""Read PE import names with checked RVA-to-file mappings (no loader execution)."""
from pathlib import Path
import struct


def pe_imports(path: Path):
    data = path.read_bytes()

    def unpack(fmt, offset):
        if offset < 0 or offset + struct.calcsize(fmt) > len(data):
            raise ValueError("Truncated PE structure")
        return struct.unpack_from(fmt, data, offset)

    if data[:2] != b"MZ":
        raise ValueError("Missing PE DOS signature")
    pe = unpack("<I", 0x3c)[0]
    if data[pe:pe + 4] != b"PE\0\0":
        raise ValueError("Missing PE signature")
    count = unpack("<H", pe + 6)[0]
    optional_size = unpack("<H", pe + 20)[0]
    optional = pe + 24
    magic = unpack("<H", optional)[0]
    if magic not in (0x10b, 0x20b) or not 1 <= count <= 4096:
        raise ValueError("Unsupported PE optional header or section count")
    directory_offset = 112 if magic == 0x20b else 96
    if optional_size < directory_offset:
        raise ValueError("Truncated optional header")
    directory_count = unpack("<I", optional + directory_offset - 4)[0]
    if directory_count < 2:
        return []
    if optional_size < directory_offset + 16:
        raise ValueError("Missing import data directory")
    import_rva, import_size = unpack("<II", optional + directory_offset + 8)
    if not import_rva:
        return []
    sections = []
    for i in range(count):
        off = optional + optional_size + i * 40
        virtual_size, address, raw_size, raw_pointer = unpack("<IIII", off + 8)
        if raw_pointer + raw_size > len(data):
            raise ValueError("PE section outside the file")
        sections.append((address, max(virtual_size, raw_size), raw_size, raw_pointer))
    header_size = unpack("<I", optional + 60)[0]

    def mapped(rva, size):
        matches = [(pointer + rva - address, pointer + raw_size)
                   for address, extent, raw_size, pointer in sections
                   if address <= rva < address + extent and rva - address + size <= raw_size]
        if rva < header_size and rva + size <= min(header_size, len(data)):
            matches.append((rva, min(header_size, len(data))))
        if len(matches) != 1:
            raise ValueError("Ambiguous or unbacked PE RVA")
        return matches[0]

    imports = []
    start, limit = mapped(import_rva, 20)
    if import_size:
        limit = min(limit, start + import_size)
    for off in range(start, min(limit, start + 4096 * 20), 20):
        if off + 20 > limit:
            break
        descriptor = unpack("<IIIII", off)
        if not any(descriptor):
            return imports
        if not descriptor[3]:
            raise ValueError("Import descriptor has no name")
        name, end = mapped(descriptor[3], 1)
        terminator = data.find(b"\0", name, min(end, name + 512))
        if terminator == -1:
            raise ValueError("Unterminated DLL name")
        text = data[name:terminator].decode("ascii")
        if not text or any(ord(c) < 32 for c in text):
            raise ValueError("Invalid DLL name")
        imports.append(text.lower())
    raise ValueError("Unterminated import directory")
