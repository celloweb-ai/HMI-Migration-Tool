"""Exercise automatic preparation with real OCR and isolated evidence."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def preparation_test_executable(messages):
    executables = []
    for line in messages:
        item = json.loads(line)
        if (item.get("reason") == "compiler-artifact" and item.get("profile", {}).get("test")
                and item.get("target", {}).get("name") == "hmi_migration_tool"
                and "lib" in item["target"].get("kind", [])
                and item.get("executable")):
            executables.append(Path(item["executable"]))
    if len(executables) != 1:
        raise RuntimeError("Expected exactly one library test executable")
    return executables[0]


def main():
    built = subprocess.run(
        ["cargo", "test", "--locked", "--no-run", "--message-format=json"],
        cwd=ROOT, text=True, capture_output=True, check=True,
    )
    harness = preparation_test_executable(built.stdout.splitlines())
    evidence = ROOT / "evidence"
    evidence.mkdir(exist_ok=True)
    # Retain this neutral run for inspection. No client model is installed or replaced.
    directory = Path(tempfile.mkdtemp(prefix="preparation-contract-", dir=evidence))
    executable = directory / harness.name
    shutil.copy2(harness, executable)
    environment = {**os.environ, "HMI_TEST_PREPARATION_ROOT": str(directory), "HMI_MIGRATION_FORCE_CPU": "1"}
    print(f"OCR preparation evidence: {directory}", flush=True)
    case = "worker::preparation::preparation_reuses_ocr_for_preview_and_png_export"
    subprocess.run([str(executable), case, "--exact", "--ignored", "--nocapture", "--test-threads=1"],
                   cwd=ROOT, env=environment, check=True)
    if not (directory / "images.zip").is_file():
        raise RuntimeError("Preparation contract did not produce an export")


if __name__ == "__main__":
    main()
