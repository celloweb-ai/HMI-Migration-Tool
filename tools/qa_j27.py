"""Extract I/O, loop and function identifiers from Honeywell Field RIO J27 AB."""
import argparse
import csv
import hashlib
import json
from pathlib import Path
import re

ID = re.compile(r"(?=.*[0-9])[A-Z0-9]+(?:[-_][A-Z0-9]+){1,5}")
HEADER = ["Tag", "Papel", "Página J27", "S/N", "I/O", "Malha", "Função"]


def records(path, expected_sha256):
    if hashlib.sha256(path.read_bytes()).hexdigest() != expected_sha256:
        raise ValueError("PDF diferente do J27 AB verificado. Revalide as colunas.")
    import pymupdf
    with pymupdf.open(path) as doc:
        for n in [*range(11, 72), 89]:
            page = doc[n-1]
            # Wireless transmitters have a separate table at a different scale.
            limits = (139, 151, 181, 203, 738, 765) if n == 89 else (19, 25, 40, 54, 478, 497)
            a, b, c, d, e, f = limits
            words = []
            for l, t, r, v, s, *_ in page.get_text("words"):
                x, y = pymupdf.Point((l+r)/2, (t+v)/2) * page.rotation_matrix
                if a <= x < d or e <= x < f:
                    words.append((x, y, s))
            rows = sorted((y, s) for x, y, s in words if a <= x < b and s.isdigit() and 73 < y < 810)
            for y, serial in rows:
                def col(left, right):
                    return " ".join(s for x, v, s in sorted(words)
                                    if left <= x < right and abs(y-v) <= (4 if n == 89 else 2.8))
                yield n, serial, col(b, c), col(c, d), col(e, f)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pdf", type=Path)
    parser.add_argument("--sha256", required=True, type=str.lower, help="SHA-256 da revisão previamente validada")
    parser.add_argument("destino", type=Path)
    args = parser.parse_args()
    args.destino.mkdir(exist_ok=True, parents=True)
    rows = list(records(args.pdf, args.sha256))
    entries, review = [], []
    for n, serial, io, loop, function in rows:
        for role, item in (("I/O", io), ("Malha", loop), ("Função", function)):
            if item in ("", "-", "SPARE", "N/A"):
                continue
            tag = re.sub(r"\s*-\s*", "-", item)
            row = [tag, role, n, serial, io, loop, function]
            (entries if ID.fullmatch(tag) else review).append(row)
    for name, items in (("tags", entries), ("revisar", review)):
        with (args.destino/(name+".csv")).open("w", encoding="utf-8-sig", newline="") as f:
            writer = csv.writer(f, delimiter=";")
            writer.writerow(HEADER)
            writer.writerows(items)
    report = dict(sha256=args.sha256, linhas=len(rows), entradas=len(entries),
                  tags_distintas=len({row[0] for row in entries}), revisar=len(review))
    (args.destino/"j27.json").write_text(json.dumps(report, indent=2)+"\n", encoding="utf-8")
    print(report)


if __name__ == "__main__":
    main()
