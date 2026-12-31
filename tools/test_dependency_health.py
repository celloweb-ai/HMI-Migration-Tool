"""Regression tests for the target-specific maintenance inventory."""
import unittest
from unittest.mock import patch
import subprocess
import json
import tempfile
import tomllib
from pathlib import Path

from check_dependency_health import ROOT, adapter_sources, cargo, classify, main, parse_tree


def report(*packages):
    return {
        "vulnerabilities": {"found": False, "count": 0},
        "warnings": {"unmaintained": [
            {"package": {"name": name, "version": version},
             "advisory": {"id": "TEST"}, "versions": {"patched": []}}
            for name, version in packages
        ]},
    }


class DependencyHealth(unittest.TestCase):
    def test_replacements_are_reachable_and_old_components_cannot_reenter_the_lock(self):
        graph = tomllib.loads((ROOT / "Cargo.lock").read_text(encoding="utf-8"))
        retired = {"chrono", "ttf-parser", "zbus_names", "zvariant", "zvariant_derive"}
        self.assertFalse(retired.intersection(p["name"] for p in graph["package"]))
        sources = adapter_sources(graph)
        self.assertEqual(sources["paste"]["name"], "pastey")
        self.assertEqual(sources["owned_ttf_parser"]["name"], "xberg-ttf-parser")
        for alias, provider in sources.items():
            with self.subTest(alias=alias):
                adapter = next(p for p in graph["package"] if p["name"] == alias)
                with patch.dict(adapter, source=provider["source"]):
                    with self.assertRaises(ValueError):
                        adapter_sources(graph)
                with patch.dict(adapter, dependencies=["unexpected"]):
                    with self.assertRaises(ValueError):
                        adapter_sources(graph)
                crate = next(p for p in graph["package"] if p.get("checksum") == provider["checksum"])
                with patch.dict(crate, source="git+https://example.invalid/replaced"):
                    with self.assertRaises(ValueError):
                        adapter_sources(graph)

    def test_reintroduced_warning_fails_after_writing_evidence_even_outside_windows(self):
        audit = dict(report(("zvariant", "5.15.2")), database={})
        with tempfile.TemporaryDirectory() as tmp:
            result = Path(tmp) / "health.json"
            def mock_cargo(cmd, *args):
                return json.dumps(audit) if cmd == "audit" else "another v1.0.0"

            with (patch("sys.argv", ["check_dependency_health.py", str(result)]),
                  patch("check_dependency_health.cargo", side_effect=mock_cargo),
                  patch("builtins.print") as printed):
                with self.assertRaisesRegex(SystemExit, "Unmaintained"):
                    main()
                printed.assert_any_call("REVIEW: TEST zvariant 5.15.2 - absent from checked trees")
            item, = json.loads(result.read_text(encoding="utf-8"))["maintenance"]
            self.assertEqual(item["name"], "zvariant")
            self.assertTrue(item["review"])
            self.assertFalse(item["targets"])

    def test_target_membership_uses_exact_version_and_identifies_host_macros(self):
        trees = {
            "msvc": parse_tree("paste v1.0.15 (proc-macro)\nchrono v0.4.45 (*)"),
            "gnu": parse_tree("chrono v0.4.46\nzvariant v5.15.2"),
        }
        warnings = classify(report(("paste", "1.0.15"), ("chrono", "0.4.45"),
                                   ("zvariant", "5.15.2"), ("zbus_names", "4.3.5")), trees)
        rows = {row["name"]: row for row in warnings}
        self.assertEqual(rows["chrono"]["targets"], {"msvc": "dependency"})
        self.assertEqual(rows["paste"]["targets"], {"msvc": "proc-macro"})
        self.assertFalse(rows["zbus_names"]["targets"])
        self.assertTrue(rows["zvariant"]["review"])

    def test_resolved_warnings_do_not_fail_and_new_dependencies_are_visible(self):
        trees = {"windows": parse_tree("updated v2.0.0")}
        self.assertEqual(classify(report(), trees), [])
        self.assertTrue(classify(report(("updated", "2.0.0")), trees)[0]["review"])

    def test_incomplete_evidence_cannot_be_mistaken_for_a_clean_result(self):
        for tree in ("", "not a cargo tree"):
            with self.assertRaises(ValueError):
                parse_tree(tree)
        result = report()
        result["vulnerabilities"] = {"found": True, "count": 1}
        with self.assertRaises(ValueError):
            classify(result, {})

    def test_cargo_failure_is_propagated(self):
        with patch("subprocess.run", return_value=subprocess.CompletedProcess([], 7, stdout="")):
            with self.assertRaises(SystemExit) as error:
                cargo("audit")
            self.assertEqual(error.exception.code, 7)
