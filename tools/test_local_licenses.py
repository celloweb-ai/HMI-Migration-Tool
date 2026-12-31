"""Licensing of local Rust dependencies in the Windows payload."""
from pathlib import Path
import tempfile
import tomllib
import unittest

from package import ROOT, copy_local_licenses


class LocalLicenseTests(unittest.TestCase):
    def test_both_adapters_ship_their_licenses_and_notices_without_sources(self):
        with tempfile.TemporaryDirectory() as tmp:
            for folder in ("adapters/pastey", "vendor/owned_ttf_parser"):
                base = ROOT / folder
                path = base / "Cargo.toml"
                pkg = tomllib.loads(path.read_text(encoding="utf-8"))["package"]
                copy_local_licenses(dict(pkg, manifest_path=str(path)), Path(tmp))
                out = Path(tmp) / "licenses" / "rust" / f'{pkg["name"]}-{pkg["version"]}'
                self.assertEqual({p.name for p in out.iterdir()}, {"LICENSE", "NOTICE"})
                for name in ("LICENSE", "NOTICE"):
                    self.assertEqual((out / name).read_bytes(), (base / name).read_bytes())

    def test_app_manifest_is_not_treated_as_a_third_party_component(self):
        with tempfile.TemporaryDirectory() as tmp:
            with self.assertRaisesRegex(ValueError, "Unexpected local dependency"):
                copy_local_licenses({"manifest_path": ROOT / "Cargo.toml"}, Path(tmp))
