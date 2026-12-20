"""Extract private raster canvases and freeze source/split identities.

Use a private configuration. Document identities, pages, images and annotations
must stay outside Git. Never silently use a PDF's administrative pages as HMI.
"""
import argparse
from collections import Counter
import hashlib
import json
from pathlib import Path
import zipfile

import numpy as np
from PIL import Image, ImageDraw
import pymupdf


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("config", type=Path)
    parser.add_argument("root", type=Path)
    args = parser.parse_args()
    config = json.loads(args.config.read_text(encoding="utf-8"))
    root = args.root.resolve()
    (root / "baseline").mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(config["baseline_zip"]) as archive:
        for source, target in [(config["baseline_model_member"], "canvas_v10.onnx"),
                               (config["baseline_contract_member"], "source_contract.json")]:
            (root / "baseline" / target).write_bytes(archive.read(source))
    samples = []
    digest_splits = {}
    for source in config["documents"]:
        pdf = Path(source["path"])
        pdf_hash = sha256(pdf.read_bytes())
        with pymupdf.open(pdf) as doc:
            for split, numbers in source["pages"].items():
                for number in numbers:
                    page = doc[number - 1]
                    large = [i for i in page.get_images(full=True) if i[2] >= 800 and i[3] >= 400]
                    if not large:
                        raise ValueError(f"No raster display: {source['alias']} page {number}")
                    chosen = max(large, key=lambda i: i[2] * i[3])
                    raw = doc.extract_image(chosen[0])
                    from io import BytesIO
                    image = Image.open(BytesIO(raw["image"])).convert("RGB")
                    digest = sha256(image.tobytes())
                    previous = digest_splits.get(digest)
                    if previous is not None and previous != split:
                        raise ValueError("Exact canvas duplicated across evaluation splits")
                    digest_splits[digest] = split
                    uid = f"{source['alias']}-{number:04d}"
                    target = root / "images" / (uid + ".png")
                    target.parent.mkdir(exist_ok=True)
                    image.save(target)
                    # A coarse visual fingerprint is retained for later grouping,
                    # never used as a class annotation or model prediction.
                    small = np.asarray(image.resize((32, 32)).convert("L"), dtype=np.int16)
                    samples.append({
                        "id": uid, "document": source["alias"], "pdf_sha256": pdf_hash,
                        "family": source["alias"] + ":" + source.get("families", {}).get(str(number), str(number)),
                        "page": number, "split": split, "image": str(target.relative_to(root)),
                        "width": image.width, "height": image.height, "rgb_sha256": digest,
                        "fingerprint": small.flatten().tolist(),
                        "annotation_status": "unreviewed",
                    })
    # Document-level held-out sources cannot contribute training/validation pages.
    for alias in {s["document"] for s in samples if s["split"] == "test"}:
        if any(s["document"] == alias and s["split"] != "test" for s in samples):
            raise ValueError("Test document also appears outside test")
    for family in {s["family"] for s in samples}:
        if len({s["split"] for s in samples if s["family"] == family}) != 1:
            raise ValueError("A display family crosses evaluation splits")
    (root / "manifest.json").write_text(json.dumps({
        "schema": 1, "seed": config["seed"],
        "baseline_sha256": sha256((root / "baseline/canvas_v10.onnx").read_bytes()),
        "samples": samples,
    }, indent=2), encoding="utf-8")
    for source in config["documents"]:
        selected = [s for s in samples if s["document"] == source["alias"]]
        for first in range(0, len(selected), 6):
            chunk = selected[first:first + 6]
            sheet = Image.new("RGB", (1860, 580 * 3), "white")
            draw = ImageDraw.Draw(sheet)
            for k, sample in enumerate(chunk):
                image = Image.open(root / sample["image"]).convert("RGB")
                image.thumbnail((920, 540))
                x, y = (k % 2) * 930, (k // 2) * 580
                sheet.paste(image, (x, y + 30))
                draw.text((x + 5, y + 5), f"{sample['id']} / {sample['split']} / {sample['width']}x{sample['height']}", fill="black")
            folder = root / "contact-sheets"
            folder.mkdir(exist_ok=True)
            sheet.save(folder / f"{source['alias']}-{first // 6 + 1}.png")
    print(json.dumps({"samples": dict(Counter(s["split"] for s in samples)),
                      "manifest": str(root / "manifest.json")}, indent=2))


if __name__ == "__main__":
    main()
