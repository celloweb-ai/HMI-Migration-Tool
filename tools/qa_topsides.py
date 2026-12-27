"""Extract the Topsides ICSS I/O list and combine the three project indexes without merging roles."""
import argparse
import csv
import hashlib
import json
import re
from pathlib import Path
from qa_j27 import ID

HEADER = ["Tag", "Papel", "Página MI20-5002", "S/N", "Instrumento", "Malha", "I/O", "Função"]


def records(path, expected_sha256):
    if hashlib.sha256(path.read_bytes()).hexdigest() != expected_sha256:
        raise ValueError("PDF diferente da lista ICSS AB verificada. Revalide as colunas.")
    import pymupdf
    with pymupdf.open(path) as doc:
        for n in range(10, 26):
            page = doc[n-1]
            words = []
            for l, t, r, b, s, *_ in page.get_text("words"):
                x, y = pymupdf.Point((l+r)/2, (t+b)/2) * page.rotation_matrix
                if (387 <= x <= 425 or 685 <= x < 990 or 4960 <= x <= 5080) and 450 < y < 6240:
                    words.append((y, x, s))
            words.sort()
            rows = [(y, s) for y, x, s in words if x <= 425 and s.isdigit()]
            i = 0
            for y, serial in rows:
                while i < len(words) and words[i][0] < y-6.5:
                    i += 1
                j = i
                while j < len(words) and words[j][0] <= y+6.5:
                    j += 1
                def col(a, b):
                    return " ".join(s for _, x, s in words[i:j] if a <= x < b)
                yield n, serial, col(685, 787), col(787, 875), col(875, 990), col(4960, 5081)


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("pdf", type=Path)
    p.add_argument("--sha256", required=True, type=str.lower, help="SHA-256 da revisão previamente validada")
    p.add_argument("destino", type=Path)
    p.add_argument("--mi20", type=Path)
    p.add_argument("--j27", type=Path)
    args = p.parse_args()
    args.destino.mkdir(exist_ok=True, parents=True)
    rows = list(records(args.pdf, args.sha256))
    entries, review = [], []
    for n, serial, *values in rows:
        for role, item in zip(HEADER[4:], values):
            if item in ("", "-", "SPARE", "N/A"):
                continue
            tag = re.sub(r"\s*-\s*", "-", item)
            (entries if ID.fullmatch(tag) else review).append([tag, role, n, serial, *values])
    for name, items in (("tags", entries), ("revisar", review)):
        with (args.destino/(name+".csv")).open("w", encoding="utf-8-sig", newline="") as f:
            writer = csv.writer(f, delimiter=";")
            writer.writerow(HEADER)
            writer.writerows(items)
    report = dict(sha256=args.sha256, linhas=len(rows), entradas=len(entries),
                  tags_distintas=len({row[0] for row in entries}), revisar=len(review))
    (args.destino/"topsides.json").write_text(json.dumps(report, indent=2)+"\n", encoding="utf-8")
    print(report)
    with (args.destino/"catalogo.csv").open("w", encoding="utf-8-sig", newline="") as f:
        writer = csv.writer(f, delimiter=";")
        writer.writerow(["Tag", "Papel", "Documento", "Página", "Linha"])
        for doc, path in (("MI20-9002", args.mi20), ("J27", args.j27),
                          ("MI20-5002", args.destino/"tags.csv")):
            if path:
                with path.open(encoding="utf-8-sig", newline="") as src:
                    records_csv = csv.reader(src, delimiter=";")
                    next(records_csv)
                    for tag, role, page, serial, *_ in records_csv:
                        writer.writerow([tag, role, doc, page, serial])


if __name__ == "__main__":
    main()
