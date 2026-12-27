"""Secondary OCR on reference boxes. OCR receives pixels only, never the expected string."""
import argparse
from concurrent.futures import ThreadPoolExecutor
import csv
import hashlib
import io
import json
from pathlib import Path
import re
import unicodedata

from qa_inventory import csv_row, load, run_tesseract


def key(s):
    return re.sub(r"\s+", "", unicodedata.normalize("NFKC", s)).upper()


def verify(args, path):
    from PIL import Image, ImageOps
    screen = path.stem
    ref = load(path)
    with Image.open(args.inspecoes / screen / "original-crop.png") as image:
        image = image.convert("RGB")
    if list(image.size) != ref["dimensions"] or hashlib.sha256(image.tobytes()).hexdigest() != ref["crop_rgb_sha256"]:
        raise ValueError("Recorte incompatível em " + screen)
    result = []
    for e in ref["elements"]:
        a, b, c, d = e["box_px"]
        if not (0 <= a < c <= image.width and 0 <= b < d <= image.height
                and (c-a)*(d-b) <= 2_000_000):
            raise ValueError("Referência fora da imagem em " + e["id"])
        tile = image.crop((a, b, c, d)).convert("L")
        raw = ImageOps.autocontrast(tile, cutoff=1)
        if sum(raw.histogram()[:128]) > raw.width*raw.height*0.5:
            raw = ImageOps.invert(raw)
        scale = max(1, min(4, round(112/float(raw.height))))
        resized = raw.resize((raw.width*scale, raw.height*scale), Image.Resampling.LANCZOS)
        readings = []
        # Both runs are unconditional. Agreement is assessed only after inference.
        for im, psm in ((resized, 7), (resized.point(lambda v: 255 if v > 135 else 0), 8)):
            stream = io.BytesIO()
            ImageOps.expand(im, border=10, fill=255).save(stream, format="PNG")
            words = run_tesseract(args.tesseract, stream.getvalue(), psm)
            readings.append(" ".join(r["text"] for r in words))
        result.append([screen, e["id"], e["text"], *readings,
                       sum(key(s) == key(e["text"]) for s in readings)])
    return result


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("inspecoes", "referencias", "destino"):
        p.add_argument(name, type=Path)
    p.add_argument("--tesseract", default="tesseract")
    p.add_argument("--workers", type=int, choices=range(1, 5), default=2)
    args = p.parse_args()
    files = sorted(args.referencias.glob("*.json"))
    if not files:
        p.error("Referências ausentes")
    with ThreadPoolExecutor(max_workers=args.workers) as pool:
        rows = [row for group in pool.map(lambda f: verify(args, f), files) for row in group]
    with args.destino.open("w", encoding="utf-8-sig", newline="") as f:
        writer = csv.writer(f, delimiter=";")
        writer.writerow(["Tela", "ID", "Referência", "Tesseract PSM7", "Tesseract PSM8", "Leituras concordantes"])
        writer.writerows(csv_row(row) for row in rows)
    print(json.dumps({"elements": len(rows), "one_or_more": sum(r[-1] > 0 for r in rows),
                      "both": sum(r[-1] == 2 for r in rows), "certification": False}))


if __name__ == "__main__":
    main()
