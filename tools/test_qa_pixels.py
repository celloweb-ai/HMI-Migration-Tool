"""Synthetic regressions for independent, read-only pixel checks."""
import csv
import hashlib
import json
import tempfile
import unittest
from pathlib import Path

import qa_pixels


def example():
    return dict(source_crop=dict(x=.125, y=.1), source_page=1, qa_gate=dict(passed=True),
                geometry=dict(rotation=0, source_size=[400, 200], crop=[100, 20, 200, 100],
                              fitted=[0, 10, 100, 50], output_size=[100, 70]))


class IndependentPixels(unittest.TestCase):
    def test_trim_title_and_incomplete_mapping(self):
        data = example()
        box = [100, 30, 150, 54]
        self.assertEqual(qa_pixels.project(data, box), ((25, 25, 50, 37), ""))
        self.assertIsNone(qa_pixels.project(data, [40, 30, 150, 54])[0])
        data["geometry"]["title_relocation"] = [dict(x=.375, y=.25, w=.125, h=.12), .05]
        self.assertEqual(qa_pixels.project(data, box)[0], (35, 25, 60, 37))
        self.assertEqual(qa_pixels.project(data, box, original=True)[0], (25, 25, 50, 37))
        self.assertIsNone(qa_pixels.project(data, [98, 30, 150, 54])[0])
        data["geometry"]["rotation"] = 1
        self.assertIsNone(qa_pixels.project(data, box)[0])

    def test_missing_detection_is_measured_even_if_the_gate_passed(self):
        try:
            from PIL import Image
        except ImportError:
            self.skipTest("Pillow")
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            case = root / "cases" / "example"
            case.mkdir(parents=True)
            (case / "quality.json").write_text(json.dumps(example()))
            crop = Image.new("RGB", (300, 110), "white")
            crop.paste("black", (105, 30, 111, 54))
            crop.save(case / "original-crop.png")
            src = Image.new("RGB", (100, 70), "white")
            src.paste("black", (28, 25, 31, 37))
            src.save(case / "comparison-original.png")
            src.save(case / "normalized.png")
            entry = dict(id="a", text="LL", box_px=[100, 30, 150, 54], remove=True)
            ref = dict(elements=[entry], dimensions=list(crop.size), source_page=1,
                       crop_rgb_sha256=hashlib.sha256(crop.tobytes()).hexdigest())
            (root / "example.json").write_text(json.dumps(ref))
            dest = root / "rows.csv"
            self.assertEqual(qa_pixels.report(case.parent, root, dest), {"revisar": 1})
            with dest.open(encoding="utf-8-sig") as f:
                row, = csv.DictReader(f, delimiter=";")
            self.assertEqual(row["Motivo"], "possível resíduo")
            self.assertEqual(row["Sobreposição"], "36")
            with self.assertRaises(FileExistsError):
                qa_pixels.report(case.parent, root, dest)
            Image.new("RGB", src.size, "white").save(case / "normalized.png")
            self.assertEqual(list(qa_pixels.measure(case, ref))[0][8], "sem indício")
            entry["remove"] = False
            self.assertEqual(list(qa_pixels.measure(case, ref))[0][9], "possível alteração")
            with self.assertRaises(ValueError):
                list(qa_pixels.measure(case, dict(ref, source_page=2)))
            with self.assertRaises(ValueError):
                list(qa_pixels.measure(case, dict(ref, crop_rgb_sha256="0" * 64)))
            with self.assertRaises(ValueError):
                list(qa_pixels.measure(case, dict(ref, elements=[entry, entry])))

    def test_no_positive_when_ink_is_missing_or_inverted(self):
        try:
            from PIL import Image
        except ImportError:
            self.skipTest("Pillow")
        white, black = [Image.new("L", (10, 10), color) for color in (255, 0)]
        self.assertTrue(qa_pixels.assess(white, white, True)[3])
        self.assertTrue(qa_pixels.assess(black, white, True)[3])
