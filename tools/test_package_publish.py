from pathlib import Path
import json
import tempfile
import unittest
import zipfile
from package import (ROOT, check_document_links, check_portable, copy_unblock_scripts,
                     copy_user_documents, publish_directory)

class PublishTest(unittest.TestCase):
    def test_old_assets_cannot_leak_into_a_new_package_and_previous_tree_is_preserved(self):
        with tempfile.TemporaryDirectory() as temporary:
            root=Path(temporary)
            destination=root/'package';destination.mkdir()
            (destination/'stale.onnx').write_bytes(b'old model')
            staging=root/'staging';staging.mkdir()
            (staging/'app.exe').write_bytes(b'current build')
            publish_directory(staging,destination,root)
            self.assertEqual([p.name for p in destination.iterdir()],['app.exe'])
            backups=list((root/'previous-packages').glob('*/stale.onnx'))
            self.assertEqual(len(backups),1)
            self.assertEqual(backups[0].read_bytes(),b'old model')
            with self.assertRaises(ValueError): publish_directory(destination,root.parent/'outside',root)

    def test_relocated_cargo_artifact_is_required_and_rechecked(self):
        from package import built_executable
        import hashlib
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "x86_64-pc-windows-msvc/release/hmi-migration-tool.exe"
            path.parent.mkdir(parents=True)
            path.write_bytes(b"current")
            digest = hashlib.sha256(b"current").hexdigest()
            proof = Path(folder) / "artifact.json"
            proof.write_text(json.dumps(dict(path=str(path), sha256=digest)), encoding="utf-8-sig")
            self.assertEqual(built_executable(proof), (path, digest))
            path.write_bytes(b"previous")
            with self.assertRaises(ValueError):
                built_executable(proof)
            path.unlink()
            with self.assertRaises(ValueError):
                built_executable(proof)


class PortableProofTest(unittest.TestCase):
    def test_selected_guides_are_self_contained_and_examples_are_explicit(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            copy_user_documents(root)
            (root / "THIRD_PARTY.md").write_text("# Notices\n", encoding="utf-8")
            check_document_links(root)
            self.assertEqual({x.name for x in (root / "templates").iterdir()}, {
                "preferences.example.json", "session.example.pivision", "tag_map.example.csv", "README.md"})
            self.assertEqual({x.name for x in (root / "docs").iterdir()}, {
                "GUIA_DE_USO.md", "USER_GUIDE.md", "INSTALADORES_WINDOWS.md", "QA_PIPELINE_33.md",
                "COBERTURA_OCR.md", "INTEGRACAO_MODELO_V12.md", "REVISAO_E_EXPORTACAO.md"})
            manuals = "\n".join(f.read_text(encoding="utf-8") for f in root.rglob("*.md"))
            examples = (root / "templates" / "README.md").read_text(encoding="utf-8")
            self.assertIn("sem referências específicas de cada página", examples)
            self.assertIn("region_revision", examples)
            self.assertNotIn("## Compatibilidade das sessões", examples)
            for marker in ("QA_PIPELINE_32.md", ".github/workflows", "gh run download",
                           "pipeline 29", "revisão UX", "## Gerar a partir do checkout"):
                self.assertNotIn(marker, manuals)
            (root / "docs/COBERTURA_OCR.md").unlink()
            with self.assertRaisesRegex(ValueError, "COBERTURA_OCR"):
                check_document_links(root)

    def test_local_link_cannot_rely_on_files_outside_the_portable_folder(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "portable"
            root.mkdir()
            (root.parent / "old.md").write_text("outdated", encoding="utf-8")
            (root / "README.md").write_text("[link](../old.md#notes)", encoding="utf-8")
            with self.assertRaisesRegex(ValueError, "old.md"):
                check_document_links(root)

    def test_both_helpers_have_to_match_source_in_directory_and_zip(self):
        with tempfile.TemporaryDirectory(prefix="portable with spaces ") as tmp:
            root = Path(tmp) / "HMI_Migration_Tool_1.2.3_Windows_x64"
            root.mkdir()
            copy_unblock_scripts(root)
            report = root / "self-test.json"
            report.write_text(json.dumps(dict(passed=True, app="HMI Migration Tool", version="1.2.3")))
            names = ("Desbloquear.cmd", "Desbloquear.ps1")

            def create_archive(change=None, moved=None):
                with zipfile.ZipFile(root.parent / f"{root.name}_Portatil.zip", "w") as z:
                    for name in names:
                        payload = b"old" if name == change else (ROOT / "tools" / name).read_bytes()
                        prefix = "other" if name == moved else root.name
                        z.writestr(f"{prefix}/{name}", payload)

            for name in names:
                create_archive(moved=name)
                with self.assertRaisesRegex(ValueError, name):
                    check_portable(root, "1.2.3")
                create_archive(change=name)
                with self.assertRaisesRegex(ValueError, name):
                    check_portable(root, "1.2.3")
                create_archive()
                check_portable(root, "1.2.3")
                (root / name).write_bytes(b"old")
                with self.assertRaisesRegex(ValueError, name):
                    check_portable(root, "1.2.3")
                copy_unblock_scripts(root)
            report.write_text(json.dumps(dict(passed=True, app="HMI Migration Tool", version="1.2.2")))
            with self.assertRaisesRegex(ValueError, "self-test"):
                check_portable(root, "1.2.3")
