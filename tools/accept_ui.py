"""Run native UI acceptance into a fresh directory and validate every capture."""
import argparse
import hashlib
from pathlib import Path
import subprocess
import tempfile
import tomllib

try:
    from .ui_evidence import validate_ui_evidence
except ImportError:
    from ui_evidence import validate_ui_evidence


ROOT = Path(__file__).resolve().parents[1]


def accept(executable, output):
    executable, output = Path(executable).resolve(), Path(output).resolve()
    if not executable.is_file() or output.exists():
        raise ValueError("A current executable and a new output directory are required")
    output.parent.mkdir(parents=True, exist_ok=True)
    staging = Path(tempfile.mkdtemp(prefix=".ui-acceptance-", dir=output.parent))
    with executable.open("rb") as binary:
        digest = hashlib.file_digest(binary, "sha256").hexdigest()
    version = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))["package"]["version"]
    with (staging / "native-run.log").open("w", encoding="utf-8") as log:
        subprocess.run([str(executable), "--ui-smoke", str(staging)], cwd=executable.parent,
                       stdout=log, stderr=subprocess.STDOUT, check=True, timeout=600)
    proof = validate_ui_evidence(staging / "ui-smoke.json", version, digest)
    # Publication is last: an existing accepted run is never overwritten.
    staging.rename(output)
    return proof


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--executable", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    args = parser.parse_args()
    accept(args.executable, args.output)
    print(args.output / "ui-smoke.json")


if __name__ == "__main__":
    main()
