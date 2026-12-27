"""Extract the two tag columns of the MI20 instrument list. Read-only QA reference."""
import argparse
import csv
import hashlib
import json
from pathlib import Path
import re

TAG = re.compile(r"[A-Z][A-Z0-9]*-[0-9]{4}[A-Z0-9]*-[0-9][A-Z0-9]*(?:-[A-Z0-9]+)?")
HEADER = ["Tag", "Papel", "Página MI20", "Linha", "Instrumento", "Função", "Unidade"]


def read_rows(path, expected_sha256):
    if hashlib.sha256(path.read_bytes()).hexdigest() != expected_sha256:
        raise ValueError("Revisão divergente. Confira as colunas antes de usar outro PDF.")
    import pymupdf
    with pymupdf.open(path) as pdf:
        for n in [*range(5, 135), *range(136, 158)]:
            page = pdf[n - 1]
            words = []
            for x, y, r, b, s, *_ in page.get_text("words"):
                center = pymupdf.Point((x + r) / 2, (y + b) / 2) * page.rotation_matrix
                if (141 if n < 135 else 118) < center.y < 802:
                    words.append((center.x, center.y, s))
            def col(left, right, y):
                return " ".join(s for x, v, s in sorted(words, key=lambda a: (round((a[1]-y)/11), a[0]))
                                if left <= x < right and abs(v - y) < 11).strip()
            if n < 135:
                rows = sorted((y, s) for x, y, s in words if 12 <= x < 44 and s.isdigit())
                for y, serial in rows:
                    yield n, serial, col(44, 124, y), col(848, 921, y), col(786, 848, y)
            else:
                # Marine table has no sequential S NO column.
                rows = sorted((y, s) for x, y, s in words if 48 <= x < 124 and "-" in s)
                for i, (y, tag) in enumerate(rows, 1):
                    yield n, f"p{n}-{i}", tag, col(926, 990, y), col(843, 926, y)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("pdf", type=Path)
    p.add_argument("--sha256", required=True, type=str.lower, help="SHA-256 da revisão previamente validada")
    p.add_argument("destino", type=Path)
    args = p.parse_args()
    args.destino.mkdir(exist_ok=True, parents=True)
    rows = list(read_rows(args.pdf, args.sha256))
    entries, unresolved = [], []
    for n, serial, primary, function, unit in rows:
        primary, function = (re.sub(r"\s*-\s*", "-", s) for s in (primary, function))
        for role, text in (("Instrumento", primary), ("Função", function)):
            if not text or text == "-":
                continue
            row = [text, role, n, serial, primary, function, unit]
            (entries if TAG.fullmatch(text) else unresolved).append(row)
    for name, items in (("tags", entries), ("revisar", unresolved)):
        with (args.destino / (name + ".csv")).open("w", encoding="utf-8-sig", newline="") as f:
            writer = csv.writer(f, delimiter=";")
            writer.writerow(HEADER)
            writer.writerows(items)
    report = dict(sha256=args.sha256, linhas=len(rows), entradas=len(entries),
                  tags_distintas=len({row[0] for row in entries}), revisar=len(unresolved))
    (args.destino/"mi20.json").write_text(json.dumps(report, indent=2)+"\n", encoding="utf-8")
    print(report)


if __name__ == "__main__":
    main()
