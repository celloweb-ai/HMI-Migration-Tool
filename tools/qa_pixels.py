"""Confronta áreas de referência com o PNG, sem depender das detecções do OCR."""
import argparse
import csv
import hashlib
import math
from collections import Counter
from pathlib import Path

from qa_inventory import csv_row, load


def project(data, box, *, original=False):
    """Map a native reference to the aligned image. Never measure a clipped glyph."""
    g = data["geometry"]
    if g["rotation"]:
        return None, "rotação exige conferência"
    w, h = g["source_size"]
    start = data["source_crop"]
    ox = math.floor(start["x"] * w + .5)
    oy = math.floor(start["y"] * h + .5)
    x, y, cw, ch = g["crop"]
    fx, fy, fw, fh = g["fitted"]
    l, t, r, b = box
    l, t, r, b = ox + l, oy + t, ox + r, oy + b
    if not (x <= l < r <= x + cw and y <= t < b <= y + ch):
        return None, "área cortada"
    # ImageGeometry::comparison fits the capture before title relocation.
    if not original and g.get("title_relocation"):
        title, dx = g["title_relocation"]
        a, c = title["x"] * w, title["y"] * h
        end_x, end_y = a + title["w"] * w, c + title["h"] * h
        if l < end_x and r > a and t < end_y and b > c:
            if l < a - 1 or r > end_x + 1 or t < c - 1 or b > end_y + 1:
                return None, "área cruza o título"
            l, r = l + dx * w, r + dx * w
    rect = (round(fx + (l - x) * fw / cw), round(fy + (t - y) * fh / ch),
            round(fx + (r - x) * fw / cw), round(fy + (b - y) * fh / ch))
    if not (fx <= rect[0] < rect[2] <= fx + fw and fy <= rect[1] < rect[3] <= fy + fh):
        return None, "área sem resolução ou fora do encaixe"
    return rect, ""


def assess(before, after, remove):
    """A dark-ink test for light panels. No contrast is never a successful removal."""
    from PIL import ImageChops
    src, dst = (im.convert("L").point(lambda i: 255 if i < 128 else 0)
                for im in (before, after))
    original, final, common = (mask.histogram()[255]
                               for mask in (src, dst, ImageChops.darker(src, dst)))
    if not original or original * 2 > before.width * before.height:
        reason = "contraste insuficiente ou polaridade inversa"
    elif remove:
        reason = "possível resíduo" if sum(after.convert("L").histogram()[:160]) else ""
    else:
        reason = "possível alteração" if common * 100 < 95 * max(original, final) else ""
    return original, final, common, reason


def measure(folder, ref):
    from PIL import Image
    data = load(folder / "quality.json")
    with Image.open(folder / "original-crop.png") as raw:
        if (data["source_page"] != ref["source_page"] or list(raw.size) != ref["dimensions"]
                or hashlib.sha256(raw.convert("RGB").tobytes()).hexdigest() != ref["crop_rgb_sha256"]):
            raise ValueError("Origem incompatível em " + folder.name)
    ids = set()
    with Image.open(folder / "comparison-original.png") as before, Image.open(folder / "normalized.png") as after:
        if before.size != after.size or list(before.size) != data["geometry"]["output_size"]:
            raise ValueError("Saída desalinhada em " + folder.name)
        for e in ref["elements"]:
            l, t, r, b = e["box_px"]
            if (not e["id"] or e["id"] in ids or type(e["remove"]) is not bool
                    or not all(type(v) is int for v in (l, t, r, b))
                    or not (0 <= l < r <= raw.width and 0 <= t < b <= raw.height)):
                raise ValueError("Referência inválida em " + folder.name)
            ids.add(e["id"])
            rect, reason = project(data, e["box_px"])
            values = ("", "", "")
            if rect:
                source, reason = project(data, e["box_px"], original=True)
                if source:
                    a, b = before.crop(source), after.crop(rect)
                    if a.size == b.size:
                        *values, reason = assess(a, b, e["remove"])
                    else:
                        reason = "título com diferença de arredondamento"
            yield [folder.name, e["id"], e["text"], "retirar" if e["remove"] else "preservar",
                   str(rect) if rect else "", *values, "revisar" if reason else "sem indício",
                   reason, data["qa_gate"]["passed"]]
    if not ids:
        raise ValueError("Referência vazia em " + folder.name)


def report(root, refs, dest):
    files = sorted(refs.glob("*.json"))
    if not files:
        raise ValueError("Nenhuma referência disponível")
    rows = [row for path in files for row in measure(root / path.stem, load(path))]
    with dest.open("x", newline="", encoding="utf-8-sig") as stream:
        writer = csv.writer(stream, delimiter=";")
        writer.writerow(["Tela", "ID", "Texto", "Esperado", "Área no PNG", "Origem", "Fundo",
                         "Sobreposição", "Conferência", "Motivo", "QA de imagem passou"])
        writer.writerows(csv_row(row) for row in rows)
    return Counter(row[8] for row in rows)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    for key in ("inspecoes", "referencias", "destino"):
        cli.add_argument(key, type=Path)
    args = cli.parse_args()
    print(report(args.inspecoes, args.referencias, args.destino))
