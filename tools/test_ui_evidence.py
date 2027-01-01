from copy import deepcopy
import hashlib
import json
from pathlib import Path
import struct
import tempfile
import unittest
import zlib
from functools import lru_cache

try:
    from .ui_evidence import STAGES, validate_ui_evidence
except ImportError:
    from ui_evidence import STAGES, validate_ui_evidence


@lru_cache(maxsize=4)
def synthetic_png(width=1, height=1):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    return (b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress((b"\0" + b"\0\0\0" * width) * height)) + chunk(b"IEND", b""))


class UiEvidenceTest(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.path = self.root / "ui-smoke.json"
        contract = json.loads(STAGES.read_text())
        self.specs = contract["stages"]
        self.digest = "1" * 64
        stages = []
        for spec in self.specs:
            width, height = contract["windows"]["minimum" if spec["minimum_window"] else "default"]
            png = synthetic_png(width, height)
            (self.root / (spec["name"] + ".png")).write_bytes(png)
            stages.append({"name": spec["name"], "verified": True,
                           "observed_step": spec["step"], "observed_prepared_pages": 3, "observed_selected_pages": 3, "observed_view": spec["view"],
                           "observed_pane": spec["pane"], "observed_language": spec["language"],
                           "observed_theme": spec["theme"], "observed_zoom": spec["target_zoom"],
                           "observed_split": spec["split"], "focus_page_id": 0, "revision": 1,
                           "observed_viewport_width": width, "observed_viewport_height": height,
                           "pixels_per_point": 1.0,
                           "observed_help_close_visible": spec.get("help_close_visible"),
                           "observed_help_close_rect": [100, height-50, width-100, height-16] if spec.get("help_close_visible") else None,
                           "observed_help_clip_rect": [0, 0, width, height] if spec.get("help_close_visible") else None,
                           "screenshot_sha256": hashlib.sha256(png).hexdigest(),
                           "screenshot_width": width, "screenshot_height": height})
        self.proof = {"schema_version": 1, "version": "test-version", "source_exe_sha256": self.digest,
                      "preferences_written": False, "errors": [], "stages": stages,
                      "screenshots": [s["name"] for s in self.specs]}

    def validate(self, proof):
        self.path.write_text(json.dumps(proof))
        return validate_ui_evidence(self.path, "test-version", self.digest)

    def test_current_named_contract_accepts_all_stages_not_hardcoded_twenty(self):
        self.assertEqual(len(self.validate(self.proof)["screenshots"]), len(self.specs))
        truncated = deepcopy(self.proof)
        truncated["screenshots"] = truncated["screenshots"][:20]
        with self.assertRaises(ValueError):
            self.validate(truncated)

    def test_capture_names_without_the_actual_mode_and_zoom_are_rejected(self):
        for index, key, wrong in [(13, "observed_view", "two_panels"),
                                  (10, "observed_zoom", 0.16),
                                  (12, "observed_viewport_width", 1360),
                                  (19, "observed_pane", "queue"),
                                  (17, "observed_prepared_pages", 2),
                                  (17, "observed_selected_pages", 2),
                                  (0, "observed_prepared_pages", 4)]:
            report = deepcopy(self.proof)
            report["stages"][index][key] = wrong
            with self.assertRaises(ValueError):
                self.validate(report)

    def test_help_close_geometry_cannot_be_certified_by_a_boolean_or_the_stage_name(self):
        for key, wrong in [("observed_help_close_visible", False),
                           ("observed_help_close_visible", None),
                           ("observed_help_close_rect", [100, 849, 1200, 883]),
                           ("observed_help_close_rect", [100, 20, 1200, float("inf")]),
                           ("observed_help_clip_rect", [100, 10, 1200, 40])]:
            proof = deepcopy(self.proof)
            proof["stages"][19][key] = wrong
            with self.subTest(key=key, wrong=wrong):
                with self.assertRaises(ValueError): self.validate(proof)

    def test_stale_binary_missing_state_and_preference_mutation_are_rejected(self):
        for key, value in [("source_exe_sha256", "0" * 64), ("stages", []),
                           ("preferences_written", True), ("schema_version", 0),
                           ("errors", ["capture failed"])]:
            report = {**self.proof, key: value}
            with self.assertRaises(ValueError):
                self.validate(report)

    def test_missing_and_replaced_capture_are_rejected(self):
        image = self.root / (self.specs[0]["name"] + ".png")
        image.unlink()
        with self.assertRaises(ValueError):
            self.validate(self.proof)

    def test_a_matching_hash_does_not_certify_truncated_or_corrupt_png_data(self):
        image = self.root / (self.specs[0]["name"] + ".png")
        stage = self.proof["stages"][0]
        valid = synthetic_png(stage["screenshot_width"], stage["screenshot_height"])
        corrupt = bytearray(valid)
        corrupt[-1] ^= 1
        for data in [valid[:33], bytes(corrupt), valid + b"trailing data"]:
            image.write_bytes(data)
            proof = deepcopy(self.proof)
            proof["stages"][0]["screenshot_sha256"] = hashlib.sha256(data).hexdigest()
            with self.assertRaises(ValueError):
                self.validate(proof)
        image.write_bytes(synthetic_png() + b"replaced")
        with self.assertRaises(ValueError):
            self.validate(self.proof)
