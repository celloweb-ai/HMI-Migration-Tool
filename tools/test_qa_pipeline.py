"""Fast, synthetic tests for the optional QA command line tools."""
import tempfile
from pathlib import Path
import unittest
from unittest.mock import patch
import subprocess

import qa_batch
import qa_fields
from qa_consolidate import propose
from qa_inventory import catalog, csv_row, run_tesseract, save
from qa_reconcile import matching, overlap, tag
import qa_mi20
import qa_j27
import qa_topsides


class Checks(unittest.TestCase):
    def test_complete_session_has_priority_and_legacy_review_still_works(self):
        from tempfile import TemporaryDirectory
        with TemporaryDirectory() as tmp:
            root = Path(tmp)
            with self.assertRaises(FileNotFoundError):
                qa_batch.input_session(root)
            for size in (85, 91, 100):
                candidate = root / f"revisao-{size}.pivision"
                candidate.touch()
                self.assertEqual(qa_batch.input_session(root), candidate)

    def test_references_reject_other_revisions_before_parsing(self):
        with tempfile.TemporaryDirectory() as folder:
            pdf = Path(folder)/"wrong.pdf"
            pdf.write_bytes(b"incorrect revision")
            for reader in [qa_mi20.read_rows, qa_j27.records, qa_topsides.records]:
                with self.assertRaises(ValueError):
                    list(reader(pdf, "0" * 64))

    def test_controlled_candidate_never_inherits_manual_actions(self):
        template = {"settings": {}, "pages": [{"regions": []}]}
        item = dict(documento="vendor", fisica=20, crop={})
        session = qa_batch.session(template, item, Path("vendor.pdf"))
        self.assertEqual(session["pages"][0]["source"]["Pdf"]["page"], 19)
        self.assertFalse(session["pages"][0]["analyzed"])
        template["pages"][0]["regions"].append({"manual": True})
        with self.assertRaises(ValueError):
            qa_batch.session(template, item, Path("vendor.pdf"))

    def test_page_qa_failure_is_a_completed_result_and_changed_manifest_is_rejected(self):
        def native(args, **_):
            d = Path(args[2])
            d.mkdir()
            (d/"normalized.png").write_bytes(b"\x89PNG\r\n\x1a\n" + b"fixture")
            save(d/"quality.json", dict(source_page=20, pipeline_version=qa_batch.RENDER_PIPELINE,
                 qa_gate=dict(passed=False, reasons=["review"]), regional_issues=[],
                 inspection_passed=False, normalization_verified=False))
            return subprocess.CompletedProcess(args, 1, stderr=b"review")
        with tempfile.TemporaryDirectory() as folder:
            settings = dict(pages=[dict(source=dict(Pdf=dict(page=19)))])
            exe = Path(folder)/"app.exe"
            exe.write_bytes(b"test")
            job = [exe, "vendor20", Path(folder), settings, None, ["v1"]]
            with patch.object(qa_batch.subprocess, "run", side_effect=native) as execute:
                result = qa_batch.inspect(job)
                self.assertEqual(result[1], "executada")
                self.assertFalse(result[2])
                self.assertFalse(result[7])
                self.assertEqual(qa_batch.inspect(job), result)
                self.assertEqual(execute.call_count, 1)
                job[-1] = ["v2"]
                with self.assertRaises(ValueError):
                    qa_batch.inspect(job)

    def test_unit_counts_require_an_in_frame_action_and_matching_proof(self):
        from qa_batch import unit_counts
        actions, checks = {}, []
        for uid, label in enumerate(["preserved", "unchanged_fragment", "verified_symbol", "remove_navigation", "preserved"]):
            proof = "cleared" if uid == 3 else label
            actions[str(uid)] = dict(policy_action=label, remove=uid == 3, proof=proof, unverified=uid == 4)
            checks.append(dict(region_uid=uid, kind="Unit", result=proof))
        q = dict(regions=[dict(uid=i, kind="Unit") for i in range(6)],
                 applied_actions=actions, qa_gate=dict(occurrences=checks))
        self.assertEqual(unit_counts(q), [6, 1, 1, 1, 1, 1, 1])
        checks[0]["result"] = "lost_unit"
        self.assertEqual(unit_counts(q), [6, 0, 1, 1, 1, 1, 2])

    def test_resume_rechecks_row_png_source_models_and_libraries(self):
        def native(args, **_):
            target = Path(args[2])
            target.mkdir()
            save(target/"quality.json", dict(source_page=20, pipeline_version=qa_batch.RENDER_PIPELINE,
                 qa_gate=dict(passed=True, reasons=[]), regional_issues=[],
                 inspection_passed=True, normalization_verified=False))
            (target/"normalized.png").write_bytes(b"\x89PNG\r\n\x1a\n" + b"fixture")
            return subprocess.CompletedProcess(args, 0, stderr=b"")

        with tempfile.TemporaryDirectory() as folder:
            base = Path(folder)
            exe = base/"app.exe"
            model = base/"models"/"cpu"/"ocr.onnx"
            model.parent.mkdir(parents=True)
            dll = base/"pdfium.dll"
            for resource in (exe, model, dll):
                resource.write_bytes(b"v1")
            job = [exe, "vendor20", base, dict(pages=[dict(source=dict(Pdf=dict(page=19)))]), None, ["v1"]]
            target = base/"vendor20"
            manifest = target/"execucao-lote.json"
            with patch.object(qa_batch.subprocess, "run", side_effect=native) as execute:
                initial = qa_batch.inspect(job)
                self.assertTrue(initial[6])
                for artifact in (target/"normalized.png", target/"quality.json", base/"vendor20.pivision",
                                 model, dll, exe):
                    original = artifact.read_bytes()
                    artifact.unlink()
                    with self.assertRaises((ValueError, OSError)):
                        qa_batch.inspect(job)
                    artifact.write_bytes(original + b" ")
                    with self.assertRaises(ValueError):
                        qa_batch.inspect(job)
                    artifact.write_bytes(original)
                    self.assertEqual(qa_batch.inspect(job), initial)
                edited = qa_batch.load(manifest)
                edited["row"][6] = False
                save(manifest, edited)
                with self.assertRaises(ValueError):
                    qa_batch.inspect(job)
                self.assertEqual(execute.call_count, 1)

    @staticmethod
    def duplicate_fixture():
        def row(uid, key, x, w):
            return dict(uid=uid, text=key, kind="Tag", remove=False, manual=False,
                        confidence=.99, rect=dict(x=x, y=.10, w=w, h=.10))
        box = dict(x=0, y=0, w=1, h=1)
        page = dict(source=dict(Pdf=dict(page=1)), analyzed=True, pipeline_version=qa_batch.PAGE_ANALYSIS,
                    analysis_source_version=dict(sha256=[1]*32), analysis_crop=box, crop=box,
                    regions=[row(11, "FT-1200-7", .2, .18), row(12, "FT-1200-72", .2, .2),
                             row(20, "FT-1200-72", .6, .2)])
        sheet = dict(page=2, identity=["01"*32], crop=box, dimensions=[100, 100],
                     words=[dict(text="FT-1200-72", score=98, box=[20, 10, 40, 20])])
        catalog = {"FT-1200-72": {("Instrumento", "A", 1, 2), ("Instrumento", "B", 3, 4)}}
        return dict(version=qa_batch.SESSION_SCHEMA, pages=[page], settings={}), sheet, catalog

    def test_prior_analysis_generation_cannot_be_reused_as_current_evidence(self):
        src, sheet, cat = self.duplicate_fixture()
        src["version"] = qa_batch.SESSION_SCHEMA - 1
        with self.assertRaises(ValueError):
            propose(src, sheet, cat)
        src["version"] = qa_batch.SESSION_SCHEMA
        src["pages"][0]["pipeline_version"] = qa_batch.PAGE_ANALYSIS - 1
        with self.assertRaises(ValueError):
            propose(src, sheet, cat)

        def stale_native(args, **_):
            destination = Path(args[2])
            destination.mkdir()
            save(destination/"quality.json", dict(
                source_page=20, pipeline_version=qa_batch.RENDER_PIPELINE - 1,
                qa_gate=dict(passed=True, reasons=[]), regional_issues=[],
                inspection_passed=True, normalization_verified=True))
            return subprocess.CompletedProcess(args, 0, stderr=b"")

        with tempfile.TemporaryDirectory() as folder:
            payload = dict(pages=[dict(source=dict(Pdf=dict(page=19)))])
            exe = Path(folder)/"app.exe"
            exe.write_bytes(b"test")
            job = [exe, "vendor20", Path(folder), payload, None, ["new-build"]]
            with patch.object(qa_batch.subprocess, "run", side_effect=stale_native):
                with self.assertRaises(ValueError):
                    qa_batch.inspect(job)
            self.assertFalse((Path(folder)/"vendor20"/"execucao-lote.json").exists())

    def test_coincident_truncation_requires_preserved_full_tag_and_two_lists(self):
        src, sheet, cat = self.duplicate_fixture()
        suggested, proof = propose(src, sheet, cat)
        self.assertEqual(len(src["pages"][0]["regions"]), 3)
        self.assertEqual([r["uid"] for r in suggested["pages"][0]["regions"]], [12, 20])
        self.assertEqual(proof[0]["uid_fragmento"], 11)
        self.assertNotIn("workflow", suggested)
        cat["FT-1200-72"].pop()
        self.assertEqual(propose(src, sheet, cat), (None, []))

    def test_doubt_and_neighboring_or_legitimate_tags_never_merge(self):
        for case in ("elsewhere", "legitimate", "pending", "weak", "several", "role"):
            with self.subTest(case=case):
                src, sheet, cat = self.duplicate_fixture()
                a, b, _ = src["pages"][0]["regions"]
                if case == "elsewhere":
                    b["rect"]["x"] += .21
                if case == "legitimate":
                    cat["FT-1200-7"] = {("Instrumento", "A", 1, 1)}
                if case == "pending":
                    a["review_choice"] = "Pending"
                if case == "weak":
                    sheet["words"][0]["score"] = 89
                if case == "several":
                    sheet["words"] *= 2
                if case == "role":
                    cat["FT-1200-72"].add(("Função", "D", 3, 5))
                self.assertEqual(propose(src, sheet, cat), (None, []))

    def test_consolidation_refuses_stale_sources_and_direct_edits(self):
        for change in ("manual", "workflow", "stale", "angle"):
            src, sheet, cat = self.duplicate_fixture()
            if change == "manual":
                src["pages"][0]["regions"][1]["manual"] = True
            if change == "workflow":
                src["workflow"] = {"approval": "old"}
            if change == "stale":
                sheet["identity"][0] = "ff"*32
            if change == "angle":
                src["pages"][0]["manual_angle"] = True
            with self.assertRaises(ValueError):
                propose(src, sheet, cat)

    def test_reader_gets_coordinates_without_answers(self):
        source = dict(source_page=7, crop_rgb_sha256="secret-free", dimensions=[90, 50],
                      elements=[dict(text="answer", id="X", kind="Tag", remove=False,
                                     box_px=[0, 1, 30, 20])])
        spec = qa_fields.geometry(source)
        self.assertEqual(spec["boxes"], [[0, 1, 30, 20]])
        self.assertNotIn("answer", str(spec))
        self.assertNotIn("Tag", str(spec))
        self.assertNotIn("remove", str(spec))

    def test_only_vacant_or_disputed_locations_are_reread(self):
        def reread(tile):
            self.assertEqual(tile, b"pixels")
            return [("ONE", .9), ("ONE", .95), ("2", .99)]
        one = dict(text="7")
        self.assertEqual(qa_fields.choose([one], None, None)["text"], "7")
        for rows in ([], [one, dict(text="1")]):
            self.assertEqual(qa_fields.choose(rows, b"pixels", reread)["text"], "ONE")
        different = qa_fields.choose([], None, lambda _: [("A", .99), ("B", .99), ("A", .70)])
        self.assertEqual(different["method"], "incerta")
        self.assertEqual(different["text"], "")

    def test_two_engines_can_challenge_a_single_incorrect_character(self):
        original = dict(text="Y", native=["Y"], method="única")
        votes = [("V", .99), ("V", .96), ("X", .99)]
        lines = [dict(text="V", mode=7, score=87), dict(text="V", mode=8, score=75)]
        out = qa_fields.reconcile_text(original, votes, lines, False)
        self.assertEqual((out["text"], out["original"], out["method"]), ("V", "Y", "dois motores"))
        self.assertEqual(original["text"], "Y")
        self.assertEqual(qa_fields.reconcile_text(original, votes, lines[:1], False)["text"], "Y")
        tie = lines + [dict(text="Y", mode=7, score=95)] * 2
        self.assertEqual(qa_fields.reconcile_text(original, votes, tie, False)["text"], "Y")

    def test_a_tight_window_cannot_truncate_a_longer_native_identifier(self):
        original = dict(text="DEVICE-21", native=["DEVICE-21"], method="única")
        votes = [("EVICE-21", .99)] * 3
        lines = [dict(text="EVICE-21", mode=n, score=99) for n in (7, 8)]
        result = qa_fields.reconcile_text(original, votes, lines, False)
        self.assertEqual(result["text"], original["text"])
        self.assertEqual(result["shorter_proposal"], "EVICE-21")

    def test_long_title_has_to_be_missing_and_agree_across_modes(self):
        empty = dict(text="", native=[], method="incerta")
        lines = [dict(text="AREA 3 MOTOR", mode=n, score=92) for n in (7, 8)]
        self.assertEqual(qa_fields.reconcile_text(empty, [], lines, True)["text"], "AREA 3 MOTOR")
        self.assertFalse(qa_fields.reconcile_text(empty, [], lines, False)["text"])
        self.assertFalse(qa_fields.reconcile_text(empty, [], lines[:1] * 2, True)["text"])
        original = dict(text="OTHER", native=["OTHER"], method="única")
        self.assertEqual(qa_fields.reconcile_text(original, [], lines, True)["text"], "OTHER")

    def test_native_and_patch_coordinates_share_the_same_crop(self):
        page = dict(crop=dict(x=.2, y=.25, w=.5, h=.5), regions=[
            dict(rect=dict(x=.3, y=.35, w=.1, h=.1), text="field"),
            dict(rect=dict(x=.6, y=.65, w=.1, h=.1), text="field")])
        rows = qa_fields.candidates(page, (200, 100), [40, 20, 80, 40])
        self.assertEqual(list(rows), page["regions"][:1])

    def test_same_identifier_elsewhere_is_not_a_match(self):
        self.assertEqual(tag(" [PI-1234-56] "), "PI-1234-56")
        self.assertIsNone(tag("COMMENT PI-1234-56"))
        self.assertIsNone(tag("100%"))
        self.assertNotEqual(tag("Al-3711-13"), tag("AI-3711-13"))
        self.assertFalse(overlap([1, 1, 10, 10], [7, 7, 20, 20]))
        q = dict(source_crop=dict(x=0.25, y=0, w=0.5, h=1))
        region = dict(rect=dict(x=0.5, y=0.3, w=0.1, h=0.1))
        sheet = dict(dimensions=[100, 100], words=[
            dict(text="PI-1234-56", box=[0, 0, 10, 10]),
            dict(text="PI-1234-56", box=[50, 30, 70, 40])])
        self.assertEqual(matching(region, q, sheet), sheet["words"][1:])

    def test_catalog_is_a_lookup_and_csv_escapes_formula_text(self):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder)/"tags.csv"
            path.write_text("Tag;Papel\nFT-1234-01;Função\n", encoding="utf-8-sig")
            self.assertEqual(catalog(path), {"FT-1234-01"})
            path.write_text("Tag\n")
            with self.assertRaises(ValueError):
                catalog(path)
            self.assertEqual(csv_row([" =1+1", "-1", "TAG", 3]), ["' =1+1", "'-1", "TAG", 3])

    def test_no_word_from_unsupported_ocr_response(self):
        with patch("qa_inventory.subprocess.run") as run:
            run.return_value.stdout = b"not a TSV"
            with self.assertRaises(ValueError):
                run_tesseract("engine", b"image", 11)
            run.return_value.stdout = b"level\tpage\n5\t1\t1\t1\t1\t1\t1\t3\t10\t7\t96\tA\n"
            self.assertEqual(run_tesseract("engine", b"image", 7)[0]["box"], [1, 3, 11, 10])
