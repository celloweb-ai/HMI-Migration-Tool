"""Validate the shared native-UI smoke contract and its captured PNGs."""
import hashlib
import json
import math
from pathlib import Path
import struct
import zlib


STAGES = Path(__file__).resolve().parents[1] / "assets/ui-smoke-stages.json"


def png_dimensions(data):
    """Validate the native renderer's noninterlaced RGB/RGBA8 PNG contract.

    Decode with an explicit pixel/byte budget; a signature and matching hash
    alone cannot establish that a screenshot is an actual complete image.
    """
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        raise ValueError("Invalid UI PNG signature")
    position = 8
    dimensions = None
    compressed = bytearray()
    idat_ended = False
    ended = False
    while position < len(data):
        if position + 12 > len(data):
            raise ValueError("Truncated UI PNG chunk")
        length = struct.unpack(">I", data[position:position + 4])[0]
        end = position + 12 + length
        if end > len(data):
            raise ValueError("Truncated UI PNG payload")
        kind = data[position + 4:position + 8]
        payload = data[position + 8:end - 4]
        crc = struct.unpack(">I", data[end - 4:end])[0]
        if zlib.crc32(kind + payload) != crc:
            raise ValueError("UI PNG checksum mismatch")
        if dimensions is None:
            if kind != b"IHDR" or length != 13:
                raise ValueError("UI PNG must start with a complete IHDR")
            width, height, depth, color, compression, filtering, interlace = struct.unpack(">IIBBBBB", payload)
            if (not width or not height or max(width, height) > 16000 or width * height > 36_000_000
                    or depth != 8 or color not in (2, 6) or compression or filtering or interlace):
                raise ValueError("UI PNG exceeds the supported screenshot dimensions or encoding")
            dimensions = width, height
            channels = 3 if color == 2 else 4
        elif kind == b"IHDR":
            raise ValueError("UI PNG has duplicate headers")
        elif kind == b"IDAT":
            if idat_ended:
                raise ValueError("UI PNG data chunks are not contiguous")
            compressed.extend(payload)
        elif kind == b"IEND":
            if length or not compressed or end != len(data):
                raise ValueError("UI PNG has no complete terminal image data")
            ended = True
            break
        else:
            if compressed:
                idat_ended = True
            if not kind[0] & 32 and kind != b"PLTE":
                raise ValueError("Unknown critical UI PNG chunk")
        position = end
    if not ended or dimensions is None:
        raise ValueError("UI PNG is missing image data or IEND")
    stride = dimensions[0] * channels + 1
    expected = stride * dimensions[1]
    decoder = zlib.decompressobj()
    try:
        decoded = decoder.decompress(compressed, expected + 1)
    except zlib.error as error:
        raise ValueError("UI PNG image data cannot be decoded") from error
    if (len(decoded) != expected or not decoder.eof or decoder.unused_data or decoder.unconsumed_tail
            or any(decoded[index] > 4 for index in range(0, len(decoded), stride))):
        raise ValueError("UI PNG scanlines are truncated, invalid or exceed their pixel budget")
    return dimensions


def validate_ui_evidence(path, version, source_exe_sha256, stages_path=STAGES):
    path = Path(path)
    if path.stat().st_size > 4 * 1024 * 1024:
        raise ValueError("UI evidence report is too large")
    proof = json.loads(path.read_text(encoding="utf-8"))
    contract = json.loads(Path(stages_path).read_text(encoding="utf-8"))
    expected = contract["stages"]
    names = [stage["name"] for stage in expected]
    if not isinstance(proof, dict):
        raise ValueError("UI evidence must be a JSON object")
    if (type(proof.get("schema_version")) is not int
            or proof.get("schema_version") != contract["schema_version"]
            or proof.get("version") != version
            or proof.get("source_exe_sha256") != source_exe_sha256
            or proof.get("errors") != [] or proof.get("preferences_written") is not False
            or proof.get("screenshots") != names):
        raise ValueError("UI evidence identity or named-stage coverage does not match this build")
    actual = proof.get("stages", [])
    if (not isinstance(actual, list) or not all(isinstance(stage, dict) for stage in actual)
            or [stage.get("name") for stage in actual] != names):
        raise ValueError("UI evidence is missing observed stage states")
    for spec, state in zip(expected, actual):
        if (state.get("verified") is not True
                or type(state.get("observed_step")) is not int
                or state.get("observed_step") != spec["step"]
                or state.get("observed_view") != spec["view"]
                or state.get("observed_pane") != spec["pane"]
                or state.get("observed_language") != spec["language"]
                or state.get("observed_theme") != spec["theme"]
                or type(state.get("revision")) is not int or state["revision"] < 0):
            raise ValueError(f"UI stage state does not match its scenario: {spec['name']}")
        for expected_key, actual_key in [("prepared_pages", "observed_prepared_pages"),
                                          ("selected_pages", "observed_selected_pages")]:
            value = state.get(actual_key)
            if type(value) is not int or value < 0 or (expected_key in spec and value != spec[expected_key]):
                raise ValueError(f"UI stage did not reach its observed page count: {spec['name']}")
        if state["observed_prepared_pages"] > state["observed_selected_pages"]:
            raise ValueError(f"UI stage has inconsistent prepared page counts: {spec['name']}")
        page = state.get("focus_page_id")
        if (page is not None and (type(page) is not int or page < 0)) or (spec["step"] >= 1 and page is None):
            raise ValueError(f"UI stage has no valid focused page: {spec['name']}")
        for expected_key, actual_key in [("target_zoom", "observed_zoom"), ("split", "observed_split")]:
            value = state.get(actual_key)
            if value is not None and (type(value) not in (float, int) or not math.isfinite(value)):
                raise ValueError(f"Invalid UI numeric state: {spec['name']}")
            if spec[expected_key] is not None and (value is None or abs(value - spec[expected_key]) > 1e-4):
                raise ValueError(f"UI stage did not exercise its requested {expected_key}: {spec['name']}")
        window = contract["windows"]["minimum" if spec["minimum_window"] else "default"]
        observed = state.get("observed_viewport_width"), state.get("observed_viewport_height")
        ppp = state.get("pixels_per_point")
        if (any(type(value) not in (float, int) or not math.isfinite(value) or abs(value - target) > 2
                for value, target in zip(observed, window))
                or type(ppp) not in (float, int) or not math.isfinite(ppp) or not 0.25 <= ppp <= 8):
            raise ValueError(f"UI stage viewport was not applied: {spec['name']}")
        if spec.get("help_close_visible") is True:
            button, clip = state.get("observed_help_close_rect"), state.get("observed_help_clip_rect")
            def valid_rect(rect):
                return (isinstance(rect, list) and len(rect) == 4
                        and all(type(v) in (int, float) and math.isfinite(v) for v in rect)
                        and rect[0] < rect[2] and rect[1] < rect[3])
            if (state.get("observed_help_close_visible") is not True
                    or not valid_rect(button) or not valid_rect(clip)
                    or not (0 <= button[0] < button[2] <= observed[0]
                            and 0 <= button[1] < button[3] <= observed[1])
                    or not (clip[0] <= button[0] and clip[1] <= button[1]
                            and button[2] <= clip[2] and button[3] <= clip[3])):
                raise ValueError(f"UI Help Close is not fully visible and unclipped: {spec['name']}")
        png = path.parent / (spec["name"] + ".png")
        if not png.is_file() or png.stat().st_size > 64 * 1024 * 1024:
            raise ValueError(f"Missing or oversized UI capture: {spec['name']}")
        data = png.read_bytes()
        if (len(data) < 33 or data[:8] != b"\x89PNG\r\n\x1a\n" or data[12:16] != b"IHDR"
                or hashlib.sha256(data).hexdigest() != state.get("screenshot_sha256")):
            raise ValueError(f"UI capture does not match its recorded bytes: {spec['name']}")
        dimensions = png_dimensions(data)
        if (not all(dimensions)
                or dimensions != (state.get("screenshot_width"), state.get("screenshot_height"))
                or any(abs(pixels - points * ppp) > 2 for pixels, points in zip(dimensions, observed))):
            raise ValueError(f"UI capture dimensions do not match: {spec['name']}")
    return proof
