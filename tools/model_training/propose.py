"""Private source-only annotation proposals. Proposals are NOT ground truth.

Every accepted/rejected component needs a reviewed decision. No ONNX output or
application cleanup result is used to generate the proposals.
"""
import argparse
import json
from pathlib import Path

import cv2
import numpy as np
from PIL import Image, ImageDraw


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("root", type=Path)
    parser.add_argument("--limit", type=int, default=12)
    parser.add_argument("--min-y", type=int, default=80)
    args = parser.parse_args()
    root = args.root
    manifest = json.loads((root / "manifest.json").read_text(encoding="utf-8"))
    records = []
    for sample in manifest["samples"]:
        rgb = np.asarray(Image.open(root / sample["image"]).convert("RGB"))
        low, high = rgb.min(2), rgb.max(2)
        neutral = ((low >= 75) & (high <= 188) & ((high.astype(int) - low) <= 18)).astype(np.uint8)
        count, labels, stats, centroids = cv2.connectedComponentsWithStats(neutral, 8)
        candidates = []
        for index in range(1, count):
            x, y, w, h, area = map(int, stats[index])
            if y < args.min_y or area < 40 or w < 6 or h < 6 or w > 100 or h > 160 or area < w * h * .4:
                continue
            component = (labels[y:y+h, x:x+w] == index).astype(np.uint8)
            solid = int(cv2.erode(component, np.ones((5, 5), np.uint8), borderType=cv2.BORDER_CONSTANT, borderValue=0).sum())
            if solid < 4 or solid < area * .04:
                continue
            candidates.append({
                "id": f"{sample['id']}-c{index}", "sample": sample["id"],
                "split": sample["split"], "bbox": [x, y, w, h],
                "area": area, "solid_core": solid,
                "component_id": index,
                "seed": [int(centroids[index][0]), int(centroids[index][1])],
                "status": "unreviewed", "origin": "source_neutral_component_proposal",
            })
        candidates.sort(key=lambda r: (-r["solid_core"], r["bbox"][1], r["bbox"][0]))
        records.extend(candidates[:args.limit])
    folder = root / "proposals-v2"
    folder.mkdir(exist_ok=True)
    (folder / "components.json").write_text(json.dumps(records, indent=2), encoding="utf-8")
    by_id = {s["id"]: s for s in manifest["samples"]}
    images = {s["id"]: Image.open(root / s["image"]).convert("RGB") for s in manifest["samples"]}
    for split in ["train", "validation", "test"]:
        items = [r for r in records if r["split"] == split]
        for start in range(0, len(items), 48):
            chunk = items[start:start+48]
            sheet = Image.new("RGB", (1440, 8 * 172), "white")
            draw = ImageDraw.Draw(sheet)
            for k, item in enumerate(chunk):
                sample = by_id[item["sample"]]
                image = images[sample["id"]]
                x, y, w, h = item["bbox"]
                # Native pixel coordinates and a bounding rectangle remain visible.
                patch = image.crop((x-25, y-25, x+w+25, y+h+25))
                patch_draw = ImageDraw.Draw(patch)
                patch_draw.rectangle((24, 24, w+26, h+26), outline="#00a0ff", width=1)
                patch.thumbnail((228, 132))
                patch = patch.resize((patch.width * 2, patch.height * 2), Image.Resampling.NEAREST)
                patch.thumbnail((228, 132), Image.Resampling.NEAREST)
                px, py = (k % 6) * 240, (k // 6) * 172
                draw.text((px + 3, py + 3), item["id"], fill="black")
                draw.text((px + 3, py + 17), str(item["bbox"]), fill="black")
                sheet.paste(patch, (px + 3, py + 34))
            sheet.save(folder / f"{split}-{start // 48 + 1:02d}.png")
    print(json.dumps({split: sum(r["split"] == split for r in records) for split in ["train", "validation", "test"]}), flush=True)


if __name__ == "__main__":
    main()
