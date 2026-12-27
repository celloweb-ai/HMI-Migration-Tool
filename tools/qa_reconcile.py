"""Reconcile spatial OCR evidence with external lists. Never assigns a point to a screen by name alone."""
import argparse
from collections import defaultdict
import csv
from pathlib import Path
import re

from qa_inventory import csv_row, digest, load, save


def tag(text):
    raw = text.strip(" \t\r\n[]()<>|:;").replace("–", "-").replace("−", "-")
    # Retain the actual reading, without approximate substitutions.
    if re.fullmatch(r"(?=.*[0-9])(?=.*[A-Za-z])[A-Za-z0-9]+(?:[-_][A-Za-z0-9]+){1,5}", raw):
        return raw.upper()
    return None


def lookup(path):
    index = defaultdict(set)
    with path.open(encoding="utf-8-sig", newline="") as f:
        for row in csv.DictReader(f, delimiter=";"):
            index[row["Tag"]].add((row["Papel"], row["Documento"], row["Página"], row["Linha"]))
    if not index:
        raise ValueError("Catálogo sem entradas")
    return index


def overlap(a, b):
    dx = max(0, min(a[2], b[2]) - max(a[0], b[0]))
    dy = max(0, min(a[3], b[3]) - max(a[1], b[1]))
    area = max(1, min((a[2]-a[0])*(a[3]-a[1]), (b[2]-b[0])*(b[3]-b[1])))
    return dx*dy/area >= 0.5


def matching(region, q, sheet):
    c, b = q["source_crop"], region["rect"]
    w, h = sheet["dimensions"]
    a = (b["x"]-c["x"])*w/c["w"]
    y = (b["y"]-c["y"])*h/c["h"]
    box = (a, y, a+b["w"]*w/c["w"], y+b["h"]*h/c["h"])
    return [r for r in sheet["words"] if overlap(box, r["box"]) and tag(r["text"])]


def source_info(entries):
    return [" | ".join(sorted({r[0] for r in entries})),
            " | ".join(sorted({f"{doc} p.{page} #{serial}" for _, doc, page, serial in entries}))]


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("catalogo", "triagem", "destino"):
        p.add_argument(name, type=Path)
    p.add_argument("--inspecoes", type=Path)
    args = p.parse_args()
    catalog = lookup(args.catalogo)
    run = load(args.triagem/"execucao.json")
    if run["errors"] or run["catalog_sha256"] != digest(args.catalogo):
        p.error("Triagem incompleta ou catálogo divergente")
    target = args.destino
    target.mkdir(exist_ok=True, parents=True)
    with (args.triagem/"triagem.csv").open(encoding="utf-8-sig", newline="") as f:
        screens = [r["Tela"] for r in csv.DictReader(f, delimiter=";")]
    if len(screens) != run["pages"] or len(set(screens)) != len(screens):
        p.error("A seleção não corresponde à execução registrada")
    checked = occurrences = matched = anchors = double = conflicts = 0
    found = set()
    with (target/"pontos.csv").open("w", encoding="utf-8-sig", newline="") as wide, \
         (target/"ocorrencias.csv").open("w", encoding="utf-8-sig", newline="") as detail:
        primary, second = csv.writer(wide, delimiter=";"), csv.writer(detail, delimiter=";")
        primary.writerow(["Tela", "OCR auxiliar", "Confiança", "Coordenadas na triagem", "Papéis", "Referências"])
        second.writerow(["Tela", "UID", "Tag OCR", "Papéis", "Referências", "Leitura sobreposta", "Situação"])
        for k in screens:
            if not re.fullmatch("[a-z]+[0-9]+", k):
                raise ValueError("Chave inválida")
            sheet = load(args.triagem/"leituras"/(k+".json"))
            for word in sheet["words"]:
                key = tag(word["text"])
                if key in catalog:
                    primary.writerow([k, word["text"], word["score"], word["box"], *source_info(catalog[key])])
                    anchors += 1
                    found.add(k)
            if not args.inspecoes or not (args.inspecoes/k/"quality.json").is_file():
                continue
            q = load(args.inspecoes/k/"quality.json")
            if q["source_page"] != sheet["page"] or any(
                    abs(q["source_crop"][a]-sheet["crop"][a]) > 0.0001 for a in ("x", "y", "w", "h")):
                raise ValueError("Divergência de recorte em " + k)
            checked += 1
            for row in q["regions"]:
                if row["kind"] != "Tag":
                    continue
                key = tag(row["text"])
                entries = catalog.get(key, set())
                peers = matching(row, q, sheet)
                corroborated = key and any(tag(r["text"]) == key for r in peers)
                different = any(tag(r["text"]) != key and r["score"] >= 80 and
                                tag(r["text"]) in catalog for r in peers)
                occurrences += 1
                matched += bool(entries)
                double += bool(entries and corroborated and not different)
                conflicts += int(different)
                state = ("Revisar sobreposição" if different else
                         "Lista e segunda leitura" if entries and corroborated else
                         "Consta na lista" if entries else "Sem correspondência exata")
                second.writerow(csv_row([k, row["uid"], row["text"], *source_info(entries),
                                 " | ".join(r["text"] for r in peers), state]))
    result = dict(telas=len(screens), tags_distintas=len(catalog), ocorrencias_auxiliares=anchors,
                  telas_com_correspondencia=len(found), inspecoes=checked, regioes_tag=occurrences,
                  em_lista=matched, lista_e_segunda_leitura=double, sobreposicoes_divergentes=conflicts,
                  certificacao=False)
    save(target/"cruzamento.json", result)
    print(result)


if __name__ == "__main__":
    main()
