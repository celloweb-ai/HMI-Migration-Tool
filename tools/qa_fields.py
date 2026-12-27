"""Read a blind position inventory. No class, action or reference text reaches the reader."""
import argparse
from collections import Counter
import csv
import hashlib
import json
from pathlib import Path
import re

from qa_inventory import CURRENT_PIPELINE, csv_row, digest, load, save, run_tesseract

ASSETS = {
    "pp-ocrv6_small_rec.onnx": "5435fd747c9e0efe15a96d0b378d5bd157e9492ed8fd80edf08f30d02fa24634",
    "ppocrv6_dict.txt": "b5f2bfe2bdd9448429e3e82b51c789775d9b42f2403d082b00662eb77e401c5d",
}


def geometry(ref):
    return {k: ref[k] for k in ("source_page", "dimensions", "crop_rgb_sha256")} | {
        "boxes": [r["box_px"] for r in ref["elements"]]}


def candidates(page, size, box):
    """Use the same dual-center and overlap tests as the application."""
    l, t, r, b = box
    crop = page["crop"]
    w, h = size
    for region in page["regions"]:
        rect = region["rect"]
        x = (rect["x"] - crop["x"])*w/crop["w"]
        y = (rect["y"] - crop["y"])*h/crop["h"]
        right = x + rect["w"]*w/crop["w"]
        bottom = y + rect["h"]*h/crop["h"]
        if not (l <= (right+x)/2 <= r and t <= (bottom+y)/2 <= b
                and x <= (r+l)/2 <= right and y <= (t+b)/2 <= bottom):
            continue
        area = max(0, min(r, right)-max(l, x))*max(0, min(b, bottom)-max(t, y))
        if area >= .35*((r-l)*(b-t) + (right-x)*(bottom-y) - area):
            yield region


def variations(tile):
    """Look for straight outer rails on the local patch; never modify the actual image."""
    import cv2
    import numpy as np
    gray = cv2.cvtColor(tile, cv2.COLOR_RGB2GRAY)
    low, high = np.percentile(gray, (2, 80))
    ink = gray < (low+high)*.5
    h, w = gray.shape
    t, b, l, r = 0, h, 0, w
    for y in np.flatnonzero(ink.mean(1) > .66):
        if y < .39*h:
            t = y+1
        if y > .61*h:
            b = y
            break
    if b-t <= h*.25:
        t, b = 0, h
    for x in np.flatnonzero(ink[t:b].mean(0) > .90):
        if x < w*.20:
            l = x+1
        if x > w*.80:
            r = x
            break
    core = gray[t:b, l:r]
    if min(core.shape) < 2:
        raise ValueError("Janela sem área suficiente para releitura")
    return tile[:, :, ::-1], core, cv2.normalize(core, None, 0, 255, cv2.NORM_MINMAX)


class LocalReader:
    def __init__(self, root):
        import onnxruntime as ort
        for name, expected in ASSETS.items():
            if digest(root/name) != expected:
                raise ValueError("Modelo ou dicionário incompatível em " + name)
        opt = ort.SessionOptions()
        opt.intra_op_num_threads = opt.inter_op_num_threads = 1
        self.model = ort.InferenceSession(str(root/"pp-ocrv6_small_rec.onnx"), opt,
                                          providers=["CPUExecutionProvider"])
        self.alphabet = [""] + (root/"ppocrv6_dict.txt").read_text(encoding="utf-8").splitlines() + [" "]

    def __call__(self, tile):
        import cv2
        import numpy as np
        batch = np.zeros((3, 3, 48, 320), dtype=np.float32)
        for i, image in enumerate(variations(tile)):
            h, w = image.shape[:2]
            width = min(320, max(10, round(w*48/h)))
            scaled = cv2.resize(image, (width, 48), interpolation=cv2.INTER_LINEAR)
            if scaled.ndim == 2:
                scaled = scaled[:, :, None]
            batch[i, :, :, :width] = scaled.transpose(2, 0, 1)/127.5 - 1
        results = []
        for out in self.model.run(None, {"x": batch})[0]:
            labels = out.argmax(1)
            take = (labels != np.roll(labels, 1)) & (labels != 0)
            take[0] = labels[0] != 0
            text = "".join(self.alphabet[int(j)] for j in labels[take]).strip()
            score = float(out[take].max(1).mean()) if any(take) else 0.
            results.append([text, score])
        return results


def choose(rows, tile, reader):
    # Only geometrically vacant or disputed positions are passed to the second stage.
    values = [r["text"].strip() for r in rows]
    if len(values) == 1 and values[0]:
        return dict(text=values[0], method="única", native=values, local=[])
    evidence = reader(tile)
    counts = Counter(s for s, score in evidence if s and score >= .90)
    winners = [s for s, n in counts.items() if n >= 2]
    return dict(text=winners[0] if len(winners) == 1 else "",
                method="releitura" if len(winners) == 1 else "incerta", native=values, local=evidence)


def supporting_lines(tile, executable):
    """One line of print. Keep conflicting outputs, including punctuation."""
    import cv2
    import numpy as np
    gray = cv2.cvtColor(tile, cv2.COLOR_RGB2GRAY)
    _, binary = cv2.threshold(gray, 0, 255, cv2.THRESH_OTSU | cv2.THRESH_BINARY)
    results = []
    for pixels, margin, tone in ((gray, 9, int(np.median(gray))), (binary, 14, 255)):
        padded = np.pad(pixels, margin, constant_values=tone)
        png = cv2.imencode(".png", padded)[1].tobytes()
        for mode in (7, 8):
            words = run_tesseract(executable, png, mode)
            if not words or len({tuple(w["line"]) for w in words}) != 1:
                continue
            results.append(dict(text=" ".join(w["text"] for w in words),
                                score=sum(w["score"] for w in words) / len(words),
                                mode=mode, binary=pixels is binary))
    return results


def reconcile_text(result, evidence, support, wide):
    """Produce a text proposal only. Preserve the original and all dissenting reads."""
    result = dict(result, original=result["text"], local=evidence, support=support)
    votes = Counter(s for s, score in evidence if s and score >= .95)
    lines = Counter(w["text"] for w in support if w["text"])
    best = [s for s, n in lines.items() if n >= 2 and n == max(lines.values())]
    if len(best) != 1:
        return result
    candidate = best[0]
    agreed = [w for w in support if w["text"] == candidate]
    # A tighter window may omit an edge glyph in *both* readers. A shorter
    # string requires a wider inspection, never overwrite a longer native span.
    if len(candidate) < len(result["text"]):
        result["shorter_proposal"] = candidate
        return result
    if candidate == result["text"]:
        return result
    if votes[candidate] >= 2 and any(w["score"] >= 80 for w in agreed):
        result.update(text=candidate, method="dois motores")
    elif (wide and not result["text"] and not result["native"] and
          len({w["mode"] for w in agreed if w["score"] >= 90}) >= 2):
        result.update(text=candidate, method="linha extensa")
    return result


def second_read(rows, tile, reader, executable):
    """An isolated candidate can still be a clipped word or a misread glyph."""
    result = choose(rows, tile, reader)
    evidence = result["local"] or reader(tile)
    votes = Counter(s for s, score in evidence if s and score >= .95)
    wide = tile.shape[1] * 48 > tile.shape[0] * 320
    conflict = any(s != result["text"] and n >= 2 for s, n in votes.items())
    if conflict or (wide and not result["text"] and not rows):
        return reconcile_text(result, evidence, supporting_lines(tile, executable), wide)
    return dict(result, original=result["text"], local=evidence, support=[])


def recognize(screen, spec, reader, tesseract=None):
    import numpy as np
    from PIL import Image
    if set(spec) != {"source_page", "dimensions", "crop_rgb_sha256", "boxes"}:
        raise ValueError("Forneça somente geometria e identidade do recorte")
    page = load(screen/"review-session.pivision")["pages"][0]
    if (page["source"]["Pdf"]["page"]+1 != spec["source_page"] or not page["analyzed"]
            or page["pipeline_version"] != CURRENT_PIPELINE or any(r["manual"] for r in page["regions"])):
        raise ValueError("A sessão deve conter a análise automática original da página")
    with Image.open(screen/"original-crop.png") as raw:
        image = raw.convert("RGB")
    w, h = image.size
    if (spec["dimensions"] != [w, h]
            or hashlib.sha256(image.tobytes()).hexdigest() != spec["crop_rgb_sha256"]):
        raise ValueError("Recorte incompatível em " + screen.name)
    readings = []
    for box in spec["boxes"]:
        l, t, r, b = box
        if not (0 <= l < r <= w and 0 <= t < b <= h and (r-l)*(b-t) <= 2_000_000):
            raise ValueError("Área de leitura inválida")
        rows = list(candidates(page, image.size, box))
        tile = np.asarray(image.crop(box))
        readings.append(second_read(rows, tile, reader, tesseract) if tesseract
                        else choose(rows, tile, reader))
    return dict(geometry=spec, readings=readings)


def verify(refs, directory, output):
    rows = []
    for path in sorted(refs.glob("*.json")):
        reference, result = load(path), load(directory/path.name)
        if geometry(reference) != result["geometry"]:
            raise ValueError("Referência de outra leitura")
        for e, r in zip(reference["elements"], result["readings"], strict=True):
            rows.append([path.stem, e["id"], e["text"], r["text"], r["method"],
                         "sim" if e["text"] == r["text"] else "não"])
    if not rows:
        raise ValueError("Inventário vazio")
    with output.open("x", encoding="utf-8-sig", newline="") as f:
        writer = csv.writer(f, delimiter=";")
        writer.writerow(["Tela", "ID", "Esperado", "Lido", "Método", "Texto exato"])
        writer.writerows(csv_row(row) for row in rows)
    print(json.dumps(dict(itens=len(rows), exatos=sum(r[-1] == "sim" for r in rows),
                          metodos=Counter(r[4] for r in rows), posicoes_fornecidas=True,
                          certificacao=False), ensure_ascii=False))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    cmd = p.add_subparsers(dest="task", required=True)
    for task, names in [("separar", ["referencias", "destino"]),
                        ("ler", ["areas", "inspecoes", "modelos", "destino"]),
                        ("conferir", ["referencias", "leituras", "destino"])]:
        sub = cmd.add_parser(task)
        for name in names:
            sub.add_argument(name, type=Path)
        if task == "ler":
            sub.add_argument("--segunda-leitura", dest="tesseract", nargs="?", const="tesseract",
                             help="Reler campos únicos e confrontar divergências com Tesseract")
    args = p.parse_args()
    if args.task == "conferir":
        verify(args.referencias, args.leituras, args.destino)
        return
    reader = LocalReader(args.modelos) if args.task == "ler" else None
    src = args.areas if reader else args.referencias
    files = sorted(src.glob("*.json"))
    if not files:
        p.error("Nenhuma página para conferir")
    args.destino.mkdir(parents=True, exist_ok=False)
    for f in files:
        if not re.fullmatch("[a-z]+[0-9]+", f.stem):
            p.error("Chave de tela inválida")
        spec = load(f)
        data = (recognize(args.inspecoes/f.stem, spec, reader, args.tesseract) if reader
                else geometry(spec))
        save(args.destino/f.name, data)


if __name__ == "__main__":
    main()
