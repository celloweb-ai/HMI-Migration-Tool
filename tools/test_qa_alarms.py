"""Checks for the read-only G18 alarm comparison report."""
import csv
import json
import tempfile
import unittest
from pathlib import Path

import qa_alarms

GEO = dict(rotation=0, crop=[100, 20, 200, 100], source_size=[400, 200],
           fitted=[0, 10, 100, 50], output_size=[100, 70])
RECT = dict(x=.375, y=.25, w=.125, h=.125)


class AlarmReview(unittest.TestCase):
    def test_position_accounts_for_crop_margin_and_fitting(self):
        self.assertEqual(qa_alarms.position(GEO, RECT), (25, 25, 50, 38))
        self.assertIsNone(qa_alarms.position(GEO, dict(RECT, x=.9)))
        shifted = dict(GEO, title_relocation=[RECT, .05])
        self.assertEqual(qa_alarms.position(shifted, RECT), (35, 25, 60, 38))
        self.assertEqual(qa_alarms.position(shifted, RECT, original=True), (25, 25, 50, 38))
        with self.assertRaises(ValueError):
            qa_alarms.position(dict(GEO, rotation=1), RECT)

    def test_prioritize_manual_review_of_changed_static_ink_and_live_residue(self):
        fixed = dict(kind="Alarm", remove=False)
        active = dict(kind="ActiveAlarm", remove=True)
        self.assertEqual(qa_alarms.assess(fixed, 21, 21), "conferir função")
        self.assertEqual(qa_alarms.assess(fixed, 21, 0), "revisar alteração")
        self.assertEqual(qa_alarms.assess(active, 0, 0), "revisar tinta")
        self.assertEqual(qa_alarms.assess(active, 21, 2), "revisar tinta")
        self.assertEqual(qa_alarms.assess(active, 21, 0), "sem tinta escura")

    def test_advisory_for_ink_beside_a_readout_requires_context_at_any_scale(self):
        def token(kind, text, x, y):
            return dict(kind=kind, text=text, remove=False, rect=dict(x=x, y=y, w=.03, h=.04))
        tag = token("Tag", "TI-1234-01", .55, .22)
        unit = token("Unit", "K", .49, .30)
        value = token("Value", "0", .41, .30)
        mode = dict(token("Status", "M", .45, .30), remove=True)
        for size in ((400, 200), (2400, 1200)):
            for text in ("L", "LL", "H", "HH"):
                candidate = token("Alarm", text, .60, .30)
                for neighbor in (value, mode):
                    rows = [tag, unit, neighbor]
                    self.assertTrue(qa_alarms.beside_readout(candidate, rows, size))
                    for row in rows:
                        self.assertFalse(qa_alarms.beside_readout(candidate, [r for r in rows if r != row], size))
                for kind in ("Alarm", "ActiveAlarm"):
                    for spelling in (text, text.title(), " " + text.lower() + " "):
                        active = dict(candidate, kind=kind, text=spelling)
                        self.assertTrue(qa_alarms.beside_readout(active, rows, size))
                        self.assertFalse(qa_alarms.beside_readout(dict(active, remove=True), rows, size))
                for kind in ("Unit", "Label"):
                    self.assertFalse(qa_alarms.beside_readout(dict(candidate, kind=kind), rows, size))
                self.assertFalse(qa_alarms.beside_readout(dict(candidate, remove=True), rows, size))
                self.assertFalse(qa_alarms.beside_readout(token("Alarm", text, .60, .6), rows, size))

    def test_four_modes_all_listed_and_inputs_unchanged(self):
        try:
            from PIL import Image
        except ImportError:
            self.skipTest("Pillow")
        with tempfile.TemporaryDirectory() as folder:
            base = Path(folder)
            case = base / "casos" / "tela&1"
            case.mkdir(parents=True)
            rows = [dict(text=text, kind="ActiveAlarm", remove=True, rect=RECT, uid=i)
                    for i, text in enumerate(("L", "LL", "H", "HH"), 1)]
            rows.append(dict(text="L", kind="Unit", remove=False, rect=RECT, uid=5))
            rows.append(dict(text="LAHH", kind="Tag", remove=False, rect=RECT, uid=6))
            data = dict(source_page=1, geometry=GEO, regions=rows)
            (case / "quality.json").write_text(json.dumps(data), encoding="utf-8")
            Image.new("RGB", (100, 70), "black").save(case / "comparison-original.png")
            Image.new("RGB", (100, 70), "white").save(case / "normalized.png")
            before = {p.name: p.read_bytes() for p in case.iterdir()}
            dest = base / "report"
            counts = qa_alarms.report(case.parent, dest)
            self.assertEqual(sum(counts.values()), 5)
            self.assertEqual(counts["L", "preservar"], 1)
            html = (dest / "index.html").read_text(encoding="utf-8")
            self.assertIn("tela&amp;1", html)
            self.assertEqual(html.count("data:image/png;base64,"), 10)
            with (dest / "ocorrencias.csv").open(encoding="utf-8-sig") as f:
                results = list(csv.DictReader(f, delimiter=";"))
            self.assertEqual([r["Texto"] for r in results], ["L", "LL", "H", "HH", "L"])
            self.assertEqual(before, {p.name: p.read_bytes() for p in case.iterdir()})
            with self.assertRaises(FileExistsError):
                qa_alarms.report(case.parent, dest)
