"""Run native --inspect for a verified J25 selection. QA rejection never skips the next page."""
import argparse
import csv
from pathlib import Path
from concurrent.futures import ThreadPoolExecutor
import hashlib
import json
import os
import re
import subprocess

from qa_inventory import PAGE_ANALYSIS, RENDER_PIPELINE, SESSION_SCHEMA, digest, load, save


def input_session(package):
    """Prefer the complete review set, retaining support for earlier sample bundles."""
    for name in ("revisao-100.pivision", "revisao-91.pivision", "revisao-85.pivision"):
        path = package / name
        if path.is_file():
            return path
    raise FileNotFoundError("Sessão de entrada ausente no pacote de QA")


def session(template, item, pdf):
    if not template["pages"]:
        raise ValueError("Sessão sem página de referência")
    page = template["pages"][0]
    if page.get("regions") or page.get("analyzed") or page.get("manual_angle"):
        raise ValueError("A sessão de entrada deve estar em branco")
    page = dict(id=0, label=f"{item['documento'].title()} {item['fisica']}",
                source={"Pdf": dict(path=str(pdf), page=item["fisica"]-1)}, selected=True,
                crop=item["crop"], regions=[], analyzed=False, pipeline_version=PAGE_ANALYSIS,
                angle=0.0, warnings=[])
    return dict(version=SESSION_SCHEMA, settings=template["settings"], pages=[page])


def inspect(job):
    exe, screen, out, payload, reference, identity = job
    target = out/screen
    manifest = target/"execucao-lote.json"
    qfile = target/"quality.json"
    if target.exists():
        if not manifest.exists() or not qfile.exists():
            raise ValueError("Execução anterior incompleta. Use um novo destino.")
        earlier = load(manifest)
        if earlier["identity"] != identity or earlier["quality_sha256"] != digest(qfile):
            raise ValueError("Execução anterior divergente. Use um novo destino.")
        return earlier["row"]
    source = out/(screen+".pivision")
    save(source, payload)
    args = [str(exe), "--inspect", str(target), str(source)]
    if reference:
        args.extend(["--ocr-reference", str(reference)])
    env = dict(os.environ, HMI_MIGRATION_FORCE_CPU="1", RAYON_NUM_THREADS="2", OMP_NUM_THREADS="1")
    env.setdefault("HMI_MIGRATION_CACHE_DIR", str((out/"cache").resolve()))
    result = subprocess.run(args, env=env, capture_output=True, timeout=1800)
    (out/(screen+".stderr.txt")).write_bytes(result.stderr)
    if result.returncode not in (0, 1) or not qfile.exists():
        raise ValueError("Inspeção interrompida. Consulte o arquivo stderr.")
    q = load(qfile)
    if (q["pipeline_version"] != RENDER_PIPELINE or
            q["source_page"] != payload["pages"][0]["source"]["Pdf"]["page"]+1 or
            bool(q["inspection_passed"]) != (result.returncode == 0)):
        raise ValueError("Resultado incompatível com a execução")
    coverage = q.get("ocr_coverage") or {}
    if reference and coverage.get("required") != len(load(reference)["elements"]):
        raise ValueError("Referência ausente ou divergente")
    row = [screen, "executada", q["qa_gate"]["passed"], len(q["regional_issues"]),
           coverage.get("matched"), coverage.get("required"), q["inspection_passed"],
           q["normalization_verified"], " | ".join(q["qa_gate"]["reasons"])]
    save(manifest, dict(identity=identity, quality_sha256=digest(qfile), row=row))
    return row


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("aplicativo", "pacote", "documentos", "destino"):
        p.add_argument(name, type=Path)
    pick = p.add_mutually_exclusive_group(required=True)
    pick.add_argument("--todas", action="store_true", help="Todas as páginas candidatas da triagem")
    pick.add_argument("--tela", action="append", help="Chave da tela. Pode ser repetida.")
    p.add_argument("--workers", type=int, choices=(1, 2, 3, 4), default=1)
    opts = p.parse_args()
    docs = load(opts.pacote/"fontes.json")["documentos"]
    template = load(input_session(opts.pacote))
    exe = opts.aplicativo.resolve(strict=True)
    exe_hash = digest(exe)
    opts.destino.mkdir(exist_ok=True, parents=True)
    screens = load(opts.pacote/"evidencias"/"triagem.json")
    checked, selected, jobs = set(), set(), []
    for item in screens:
        key = item["chave"]
        if not item["candidata"] or not (opts.todas or key in opts.tela):
            continue
        family = item["documento"]
        doc = docs[family]
        pdf = opts.documentos/doc["nome"]
        if (pdf.parent.resolve() != opts.documentos.resolve() or not re.fullmatch("[a-z]+[0-9]+", key)
                or key in selected or key != family+str(item["fisica"])
                or not 1 <= item["fisica"] <= doc["paginas"]):
            p.error("Documento ou chave inválida")
        if family not in checked and digest(pdf) != doc["sha256"]:
            p.error("Documento divergente em " + family)
        checked.add(family)
        selected.add(key)
        ref = opts.pacote/"referencias"/(key+".json")
        added = opts.pacote/"ampliacao"/"referencias"/(key+".json")
        reference = ref if ref.is_file() else added if added.is_file() else None
        payload = session(template, item, pdf.resolve(strict=True))
        signature = [exe_hash, doc["sha256"], digest(reference) if reference else None,
                     hashlib.sha256(json.dumps(payload, sort_keys=True).encode()).hexdigest()]
        jobs.append((exe, key, opts.destino, payload, reference, signature))
    if not jobs or (opts.tela and set(opts.tela) != selected):
        p.error("Seleção vazia ou página fora da triagem")
    failed = pending = 0
    with (opts.destino/"lote.csv").open("w", newline="", encoding="utf-8-sig") as f, \
            ThreadPoolExecutor(max_workers=opts.workers) as pool:
        writer = csv.writer(f, delimiter=";")
        writer.writerow(["Tela", "Execução", "QA imagem", "Regiões pendentes", "Acertos",
                         "Referências", "Inspeção", "Normalização verificada", "Motivos"])
        tasks = [(job[1], pool.submit(inspect, job)) for job in jobs]
        for name, future in tasks:
            try:
                row = future.result()
                pending += int(not row[6])
            except (OSError, KeyError, ValueError, subprocess.SubprocessError) as exc:
                row = [name, "falha", "", "", "", "", "", "", str(exc)]
                failed += 1
            print(name, row[1], flush=True)
            writer.writerow(row)
            f.flush()
    return 2 if failed else int(bool(pending))


if __name__ == "__main__":
    raise SystemExit(main())
