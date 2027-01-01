"""Independent screen inventory. Candidate text never authorizes removal or a QA pass."""
import argparse
import concurrent.futures
import csv
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

# Bind current candidate tools to the application's analysis generation.
# Historical evidence remains immutable and must use its original tool snapshot.
# Mirrors src/versions.rs. Inspection artifacts can be validated outside the repository.
SESSION_SCHEMA = 37
PAGE_ANALYSIS = 41
RENDER_PIPELINE = 42


def csv_row(values):
    """Force spreadsheet applications to treat OCR strings as text."""
    return ["'" + value if isinstance(value, str) and value.lstrip().startswith(
        ("=", "+", "@", "-")) else value for value in values]


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for block in iter(lambda: f.read(1024 * 1024), b""):
            h.update(block)
    return h.hexdigest()


def load(p):
    return json.loads(p.read_bytes())


def save(p, obj):
    with tempfile.NamedTemporaryFile(dir=p.parent, mode="w", encoding="utf-8", delete=False) as f:
        json.dump(obj, f, ensure_ascii=False, allow_nan=False)
        f.write("\n")
    os.replace(f.name, p)


def run_tesseract(exe, image, mode):
    command = [exe, "stdin", "stdout", "-l", "eng", "--psm", str(mode), "tsv"]
    result = subprocess.run(command, input=image, capture_output=True, timeout=120,
                            env=dict(os.environ, OMP_THREAD_LIMIT="1"), check=True)
    records = []
    lines = result.stdout.decode("utf-8").splitlines()
    if not lines or not lines[0].startswith("level\t"):
        raise ValueError("Formato de retorno incompatível")
    for line in lines[1:]:
        row = line.split("\t", 11)
        if len(row) != 12:
            raise ValueError("Registro de OCR incompleto")
        if row[0] != "5" or not row[-1].strip():
            continue
        x, y, w, h = map(int, row[6:10])
        if w > 0 and h > 0:
            records.append(dict(text=row[11].strip(), score=float(row[10]),
                                box=[x, y, x+w, y+h], line=row[2:5]))
    return records


def recognize(job):
    # PyMuPDF is process-safe, not thread-safe. Open the PDF inside each worker.
    import pymupdf
    v, pdf, engine, folder, signature = job
    f = folder / (v["chave"] + ".json")
    if f.exists() and load(f).get("identity") == signature:
        return len(load(f)["words"])
    with pymupdf.open(pdf) as doc:
        page = doc[v["fisica"]-1]
        x, y, w, h = (v["crop"][p] for p in ("x", "y", "w", "h"))
        box = pymupdf.Rect(x * page.rect.width, y * page.rect.height,
                           (x+w) * page.rect.width, (y+h) * page.rect.height)
        if not (w > 0 and h > 0 and page.rect.contains(box)
                and 0 < v["w"] * v["h"] <= 50_000_000):
            raise ValueError("Geometria inválida")
        image = page.get_pixmap(matrix=pymupdf.Matrix(v["w"]/box.width, v["h"]/box.height),
                                clip=box, colorspace=pymupdf.csGRAY)
        words = run_tesseract(engine, image.tobytes("png"), 11)
        save(f, dict(identity=signature, page=v["fisica"], dimensions=[image.width, image.height],
                     crop=v["crop"], words=words))
    return len(words)


def catalog(path):
    if not path:
        return None
    with path.open(encoding="utf-8-sig", newline="") as f:
        values = {re.split("[;,\\t]", line.strip(), maxsplit=1)[0].strip(' "').upper()
                  for line in f if line.strip()}
    values.discard("TAG")
    if not values:
        raise ValueError("Lista de instrumentos vazia")
    return values


def main():
    import pymupdf
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("manifesto", "triagem", "documentos", "destino"):
        p.add_argument(name, type=Path)
    p.add_argument("--workers", type=int, choices=range(1, 5), default=2)
    p.add_argument("--tesseract", default="tesseract")
    p.add_argument("--tags", type=Path, help="Lista independente em UTF-8, uma tag na primeira coluna.")
    p.add_argument("--tela", action="append", help="Chave da página. Pode ser repetida.")
    args = p.parse_args()
    docs = load(args.manifesto)["documentos"]
    master = catalog(args.tags)
    version = subprocess.check_output([args.tesseract, "--version"], text=True).splitlines()[0]
    pages = [v for v in load(args.triagem) if v["candidata"] and
             (not args.tela or v["chave"] in args.tela)]
    if not pages or len({t["chave"] for t in pages}) != len(pages):
        p.error("Seleção vazia ou chaves repetidas")
    folder = args.destino / "leituras"
    folder.mkdir(exist_ok=True, parents=True)
    jobs, checked = [], set()
    for v in pages:
        key, family = v["chave"], v["documento"]
        if not re.fullmatch("[a-z]+[0-9]+", key) or key != family + str(v["fisica"]) or v["fisica"] < 1:
            p.error("Página inválida")
        doc = docs[family]
        pdf = args.documentos / doc["nome"]
        if pdf.parent.resolve() != args.documentos.resolve():
            p.error("Nome de PDF inválido")
        if family not in checked and digest(pdf) != doc["sha256"]:
            p.error("PDF divergente em " + family)
        checked.add(family)
        signature = [doc["sha256"], v["fisica"], v["crop"], v["w"], v["h"],
                     version, pymupdf.VersionBind, "gray-psm11-eng-v1"]
        jobs.append((v, pdf, args.tesseract, folder, signature))
    failures = []
    with concurrent.futures.ProcessPoolExecutor(max_workers=args.workers) as pool:
        work = {pool.submit(recognize, job): job[0]["chave"] for job in jobs}
        for n, future in enumerate(concurrent.futures.as_completed(work), 1):
            key = work[future]
            try:
                print(n, key, future.result(), flush=True)
            except Exception as err:
                failures.append(key)
                print(key, str(err), file=sys.stderr, flush=True)
    # Preserve failures explicitly. Never include data from a stale file in the totals.
    with (args.destino / "triagem.csv").open("w", newline="", encoding="utf-8-sig") as f:
        writer = csv.writer(f, delimiter=";")
        writer.writerow(["Tela", "Página", "Execução", "Palavras", "Confiança abaixo de 80",
                         "Identificadores candidatos", "Candidatos fora da lista"])
        for v in pages:
            key = v["chave"]
            if key in failures:
                writer.writerow([key, v["fisica"], "falha", "", "", "", ""])
                continue
            words = load(folder / (key + ".json"))["words"]
            ids = {r["text"].upper() for r in words if re.fullmatch(
                r"(?=.*\d)[A-Za-z0-9]{1,9}(?:-[A-Za-z0-9]{1,12}){1,3}", r["text"])}
            writer.writerow([key, v["fisica"], "com leitura" if words else "sem leitura", len(words),
                             sum(r["score"] < 80 for r in words), len(ids),
                             ", ".join(sorted(ids-master)) if master is not None else ""])
    save(args.destino / "execucao.json", dict(engine=version, pages=len(pages), errors=failures,
         catalog_sha256=digest(args.tags) if args.tags else None, is_certification=False))
    return int(bool(failures))


if __name__ == "__main__":
    raise SystemExit(main())
