from pathlib import Path
import json
import re
import tempfile
import tomllib
import unittest
from unittest.mock import patch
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
    def test_missing_release_criteria_cannot_fall_back_to_an_older_pipeline(self):
        with tempfile.TemporaryDirectory() as tmp, patch("package.package_version", return_value="0.0.0"):
            with self.assertRaisesRegex(FileNotFoundError, r"QA_0\.0\.0\.md"):
                copy_user_documents(Path(tmp))

    def test_selected_guides_are_self_contained_and_examples_are_explicit(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            copy_user_documents(root)
            (root / "THIRD_PARTY.md").write_text("# Notices\n", encoding="utf-8")
            check_document_links(root)
            self.assertEqual({x.name for x in (root / "templates").iterdir()}, {
                "preferences.example.json", "session.example.pivision", "tag_map.example.csv", "README.md"})
            version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
            criteria = f"QA_{version}.md"
            self.assertEqual({x.name for x in (root / "docs").iterdir()}, {
                "GUIA_DE_USO.md", "USER_GUIDE.md", "INSTALADORES_WINDOWS.md", criteria,
                "COBERTURA_OCR.md", "INTEGRACAO_MODELO_V12.md", "REVISAO_E_EXPORTACAO.md"})
            self.assertEqual((root / "docs/USER_GUIDE.md").read_bytes(), (ROOT / "docs/USER_GUIDE.md").read_bytes())
            self.assertIn(f"]({criteria})", (root / "docs/GUIA_DE_USO.md").read_text(encoding="utf-8"))
            qa = (root / "docs" / criteria).read_text(encoding="utf-8")
            versions = (ROOT / "src/versions.rs").read_text(encoding="utf-8")
            pipeline = re.search(r"const RENDER_PIPELINE:\s*u32\s*=\s*(\d+);", versions).group(1)
            self.assertRegex(qa, rf"pipeline {pipeline}\b")
            for marker in ("## Decisões e bloqueios", "## Comparação visual", "--inspect", "Tags.xlsx"):
                self.assertIn(marker, qa)
            self.assertNotIn("cargo test", qa)
            manuals = "\n".join(f.read_text(encoding="utf-8") for f in root.rglob("*.md"))
            examples = (root / "templates" / "README.md").read_text(encoding="utf-8")
            self.assertIn("sem referências específicas de cada página", examples)
            self.assertIn("region_revision", examples)
            self.assertNotIn("## Compatibilidade das sessões", examples)
            for marker in ("QA_PIPELINE_", "RELEASE_LOCAL_WINDOWS.md", ".github/workflows", "gh run download",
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


class VerifiedAssetCopyTest(unittest.TestCase):
    def test_divergent_runtime_and_copy_time_mutation_are_rejected(self):
        from package import copy_verified_asset
        import hashlib
        import shutil
        with tempfile.TemporaryDirectory() as tmp:
            source, target = Path(tmp)/"onnxruntime.dll", Path(tmp)/"staged.dll"
            pinned = hashlib.sha256(b"canonical Windows fixture").hexdigest()
            source.write_bytes(b"\x7fELF local test runtime")
            with self.assertRaisesRegex(RuntimeError,"integrity"):
                copy_verified_asset(source,target,pinned)
            self.assertFalse(target.exists())
            source.write_bytes(b"canonical Windows fixture")
            copy_verified_asset(source,target,pinned)
            self.assertEqual(source.read_bytes(),target.read_bytes())
            def corrupt(src,dst): dst.write_bytes(b"changed during copy")
            with patch("package.shutil.copy2",side_effect=corrupt), self.assertRaisesRegex(RuntimeError,"staging"):
                copy_verified_asset(source,target,pinned)
