"""Compatibility checks for the library, tooling and persisted domain revisions."""
import json
from pathlib import Path
import re
import unittest
from unittest.mock import patch

import accept_preparation
import qa_batch
import qa_inventory

ROOT = Path(__file__).resolve().parents[1]


class ArchitectureTests(unittest.TestCase):
    def test_pixel_operations_are_a_leaf(self):
        primitives = (ROOT / "src/pixel_ops.rs").read_text(encoding="utf-8")
        self.assertNotRegex(primitives, r"\bcrate::")
        for name in ("luma", "px_sat", "dominant", "median_rgb_of", "rotate"):
            self.assertRegex(primitives, rf"\bfn {name}\(")

    def test_preparation_selects_only_the_library_test_harness(self):
        def artifact(name, kind, test=True):
            return json.dumps(dict(reason="compiler-artifact", profile=dict(test=test),
                                   target=dict(name=name, kind=[kind]), executable=kind + ".exe"))

        messages = [artifact("hmi-migration-tool", "bin"), artifact("cli", "test"),
                    artifact("hmi_migration_tool", "lib", False), artifact("other", "lib")]
        select = accept_preparation.preparation_test_executable
        with self.assertRaises(RuntimeError):
            select(messages)
        harness = artifact("hmi_migration_tool", "lib")
        self.assertEqual(select(messages + [harness]), Path("lib.exe"))
        with self.assertRaises(RuntimeError):
            select([harness, harness])

    def test_inspection_and_rust_use_the_same_independent_revisions(self):
        source = (ROOT / "src/versions.rs").read_text(encoding="utf-8")
        values = dict(re.findall(r"const (\w+):\s*u32\s*=\s*(\d+);", source))
        for key in ("SESSION_SCHEMA", "PAGE_ANALYSIS", "RENDER_PIPELINE"):
            self.assertEqual(int(values[key]), getattr(qa_inventory, key), key)
        self.assertIn("THUMBNAIL_CACHE", values)

    def test_session_and_page_can_advance_without_changing_rendering(self):
        template = {"settings": {}, "pages": [{}]}
        item = {"crop": {}, "documento": "test", "fisica": 1}
        with patch.multiple(qa_batch, SESSION_SCHEMA=5, PAGE_ANALYSIS=9, RENDER_PIPELINE=17):
            result = qa_batch.session(template, item, "example.pdf")
        self.assertEqual(result["version"], 5)
        self.assertEqual(result["pages"][0]["pipeline_version"], 9)
