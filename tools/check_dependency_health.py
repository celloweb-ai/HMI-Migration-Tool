"""Run cargo-audit and distinguish lockfile maintenance warnings from target builds."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile
import tomllib

ROOT = Path(__file__).resolve().parents[1]

# Triage history, not an allowlist. Warnings are always included and a
# disappearing advisory must never break the next release.
WINDOWS = {"chrono", "paste", "ttf-parser"}
LOCK_ONLY = {"zbus_names", "zvariant", "zvariant_derive"}


def parse_tree(text):
    packages = {}
    for line in text.splitlines():
        match = re.fullmatch(r"([\w-]+) v(\S+)(.*)", line)
        if not match:
            raise ValueError(f"Could not interpret cargo tree output: {line!r}")
        name, version, suffix = match.groups()
        packages[name, version] = "proc-macro" if "(proc-macro)" in suffix else "dependency"
    if not packages:
        raise ValueError("Empty dependency tree")
    return packages


def classify(report, trees):
    if report["vulnerabilities"]["found"] or report["vulnerabilities"]["count"]:
        raise ValueError("cargo audit reported vulnerabilities")
    rows = []
    for warning in report["warnings"].get("unmaintained", []):
        package = warning["package"]
        name, version = package["name"], package["version"]
        targets = {target: deps[name, version] for target, deps in trees.items()
                   if (name, version) in deps}
        rows.append({
            "name": name,
            "version": version,
            "id": warning["advisory"]["id"],
            "upstream": warning["advisory"].get("url"),
            "patched": warning["versions"]["patched"],
            "targets": targets,
            "review": name not in WINDOWS | LOCK_ONLY or (name in LOCK_ONLY and bool(targets)),
        })
    return sorted(rows, key=lambda row: (row["name"], row["version"]))


def cargo(*args):
    result = subprocess.run(["cargo", *args], cwd=ROOT, stdout=subprocess.PIPE,
                            encoding="utf-8", check=False)
    if result.returncode:
        print(result.stdout)
        raise SystemExit(result.returncode)
    return result.stdout


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    # A synchronized Cargo home may contain desktop.ini under advisory-db.
    # Fetch a fresh, isolated database. Do not relax freshness or ignore errors.
    with tempfile.TemporaryDirectory(prefix="hmi-rustsec-") as temp:
        report = json.loads(cargo("audit", "--json", "--db", str(Path(temp) / "db")))
    targets = tomllib.loads((ROOT / "deny.toml").read_text(encoding="utf-8"))["graph"]["targets"]
    trees = {
        target: parse_tree(cargo("tree", "--locked", "--target", target, "--edges",
                                 "normal,build", "--prefix", "none", "--format", "{p}"))
        for target in targets
    }
    warnings = classify(report, trees)
    summary = {
        "lock_sha256": hashlib.sha256((ROOT / "Cargo.lock").read_bytes()).hexdigest(),
        "database": report["database"],
        "target_package_counts": {target: len(deps) for target, deps in trees.items()},
        "maintenance": warnings,
        "other_warnings": {k: v for k, v in report["warnings"].items() if k != "unmaintained"},
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(summary, indent=2) + "\n", encoding="utf-8")
    for warning in warnings:
        targets = ", ".join(f"{name} ({kind})" for name, kind in warning["targets"].items())
        level = "REVIEW" if warning["review"] else "maintenance"
        print(f"{level}: {warning['id']} {warning['name']} {warning['version']}"
              f" - {targets or 'absent from checked trees'}")
    for kind, entries in summary["other_warnings"].items():
        print(f"REVIEW: {kind} {json.dumps(entries)}")
    print(f"Maintenance warnings: {len(warnings)}. Report: {args.output}")


if __name__ == "__main__":
    main()
