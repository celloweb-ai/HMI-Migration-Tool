"""Propose a separate review session for a truncated, overlapping OCR tag.
A tag at a different position is always a separate occurrence. No pixels are erased.
"""
import argparse
from collections import defaultdict
from pathlib import Path
import re

from qa_inventory import PAGE_ANALYSIS, SESSION_SCHEMA, digest, load, save
from qa_reconcile import lookup, matching, tag


def eligible(row):
    return (row["kind"] == "Tag" and not row["manual"] and not row["remove"]
            and not row.get("removal_requested") and row.get("review_choice") is None
            and (row.get("confidence") or 0) >= .95)


def contained(short, full):
    a, b = short["rect"], full["rect"]
    if not (0 < a["w"] < b["w"] and 0 < a["h"] and 0 < b["h"]):
        return False
    return (abs(a["x"] - b["x"]) < b["w"] * .08 and a["w"] >= b["w"] * .72
            and abs((a["y"] + a["h"]/2) - (b["y"] + b["h"]/2)) <= b["h"] * .15
            and a["y"] >= b["y"] - b["h"] * .05
            and a["y"] + a["h"] <= b["y"] + b["h"] * 1.05
            and a["x"] + a["w"] <= b["x"] + b["w"])


def duplicates(page, sheet, catalog):
    by_tag = defaultdict(list)
    for row in page["regions"]:
        if row["kind"] == "Tag":
            by_tag[tag(row["text"])].append(row)
    crop = {"source_crop": page["crop"]}
    for short in page["regions"]:
        partial = short["text"]
        if (not eligible(short) or not re.fullmatch(r"[A-Z]{2,5}-[0-9]{4}-[0-9]", partial)
                or partial in catalog):
            continue
        peers = matching(short, crop, sheet)
        if len(peers) != 1 or peers[0]["score"] < 90:
            continue
        key = peers[0]["text"]
        if not re.fullmatch(re.escape(partial) + r"[0-9]", key):
            continue
        sources = defaultdict(set)
        for role, doc, _, _ in catalog.get(key, set()):
            sources[role].add(doc)
        if len(sources) != 1 or len(next(iter(sources.values()))) < 2:
            continue
        near = [r for r in by_tag[key] if contained(short, r)]
        if (len(near) == 1 and eligible(near[0]) and near[0]["text"] == key
                and matching(near[0], crop, sheet) == peers):
            yield dict(fragmento=partial, uid_fragmento=short["uid"], tag=key,
                       uid_completo=near[0]["uid"], apoio=peers[0], fontes=sorted(catalog[key]))


def propose(src, sheet, catalog):
    if src["version"] != SESSION_SCHEMA or len(src["pages"]) != 1 or src.get("workflow"):
        raise ValueError(f"Use a sessão individual de inspeção do formato {SESSION_SCHEMA}")
    page = src["pages"][0]
    if (not page["analyzed"] or page["pipeline_version"] != PAGE_ANALYSIS
            or page["source"]["Pdf"]["page"] + 1 != sheet["page"]
            or bytes(page["analysis_source_version"]["sha256"]).hex() != sheet["identity"][0]
            or any(abs(page["crop"][n] - sheet["crop"][n]) > 1e-6 for n in "xywh")
            or page["crop"] != page["analysis_crop"] or page.get("manual_angle")
            or page.get("readout_links") or page.get("pixel_cleanups")
            or any(row["manual"] for row in page["regions"])
            or len({r["uid"] for r in page["regions"]}) != len(page["regions"])):
        raise ValueError("A sessão deve ser automática e coincidir com o PDF, página e recorte")
    changes = list(duplicates(page, sheet, catalog))
    skip = {r["uid_fragmento"] for r in changes}
    if not skip:
        return None, []
    # A fresh review is required. Discard any inherited export approval.
    output = dict(page, regions=[r for r in page["regions"] if r["uid"] not in skip])
    return dict(version=SESSION_SCHEMA, settings=src["settings"], pages=[output]), changes


def main():
    p = argparse.ArgumentParser(description=__doc__)
    for arg in ("catalogo", "triagem", "inspecoes", "destino"):
        p.add_argument(arg, type=Path)
    p.add_argument("--lote", action="store_true", help="Também reunir as sessões para revisão")
    args = p.parse_args()
    run = load(args.triagem / "execucao.json")
    if run["errors"] or run["catalog_sha256"] != digest(args.catalogo):
        p.error("Triagem incompleta ou catálogo divergente")
    catalog = lookup(args.catalogo)
    sessions = sorted(args.inspecoes.glob("*/review-session.pivision"))
    if not sessions:
        p.error("Nenhuma sessão de inspeção")
    result, batch = {}, None
    order = {"topside": 0, "marine": 1, "vendor": 2}
    seen = set()
    for path in sessions:
        key = path.parent.name
        sheet = load(args.triagem / "leituras" / (key+".json"))
        source = load(path)
        proposal, changes = propose(source, sheet, catalog)
        if args.lote:
            current = proposal or source
            if batch is None:
                batch = dict(version=SESSION_SCHEMA, settings=current["settings"], pages=[])
            if batch["settings"] != current["settings"]:
                p.error("Configurações diferentes entre inspeções")
            page = current["pages"][0]
            doc = page["source"]["Pdf"]
            value = (sheet["identity"][0], sheet["page"])
            if value in seen or not page["selected"] or doc["page"] != sheet["page"]-1:
                p.error("Página repetida ou fora da seleção")
            seen.add(value)
            batch["pages"].append(page)
        if proposal:
            result[key] = (proposal, changes)
    args.destino.mkdir(parents=True, exist_ok=False)
    for key, (proposal, changes) in result.items():
        save(args.destino / (key+".pivision"), proposal)
        save(args.destino / (key+".json"), changes)
    if batch:
        def sort_key(page):
            family = page["label"].split()[0].lower()
            return order.get(family, 3), page["source"]["Pdf"]["page"]
        batch["pages"].sort(key=sort_key)
        for n, page in enumerate(batch["pages"]):
            page["id"] = n
        save(args.destino/"lote-para-revisao.pivision", batch)
    print(f"{len(sessions)} sessões examinadas, {len(result)} propostas para revisão")


if __name__ == "__main__":
    main()
