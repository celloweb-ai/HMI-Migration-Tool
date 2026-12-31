"""Compara L, LL, H e HH na captura e no fundo. Requer Pillow. Não altera o projeto."""
import argparse
import base64
import csv
import html
import io
import math
from collections import Counter
from pathlib import Path

from qa_inventory import csv_row, load

TYPES = ("L", "LL", "H", "HH")
HEADER = ("Tela", "Página", "ID", "Texto", "Classe", "Ação", "Área no PNG",
          "Pixels escuros na origem", "Pixels escuros no fundo", "Conferência")


def position(g, rect, *, original=False):
    """Only the normalized layer relocates the title."""
    if g["rotation"] != 0:
        raise ValueError("Rever o mapeamento de rotação antes de medir")
    w, h = g["source_size"]
    x, y, cw, ch = g["crop"]
    fx, fy, fw, fh = g["fitted"]
    x0, y0 = rect["x"] * w - x, rect["y"] * h - y
    dx, dy = rect["w"] * w, rect["h"] * h
    if not original and g.get("title_relocation"):
        title, shift = g["title_relocation"]
        if (0 <= (x + x0 + dx / 2) / w - title["x"] <= title["w"] and
                0 <= (y + y0 + dy / 2) / h - title["y"] <= title["h"]):
            x0 += shift * w
    left, top = max(0, x0), max(0, y0)
    right, bottom = min(cw, x0 + dx), min(ch, y0 + dy)
    if right <= left or bottom <= top:
        return None
    return (math.floor(fx + left * fw / cw), math.floor(fy + top * fh / ch),
            math.ceil(fx + right * fw / cw), math.ceil(fy + bottom * fh / ch))


def assess(r, before, after):
    if r["kind"] == "ActiveAlarm" and r["remove"]:
        if not before or after:
            return "revisar tinta"
        return "sem tinta escura"
    if r["remove"] or (before and not after):
        return "revisar alteração"
    return "conferir função"


def beside_readout(token, regions, size):
    """Priority for visual review only. Do not infer an alarm from a lone letter."""
    if (token["kind"] not in ("Alarm", "ActiveAlarm") or token["remove"]
            or token["text"].strip().upper() not in TYPES):
        return False
    box = token["rect"]
    width, height = size
    em = box["h"] * height
    if em <= 0 or not 0 < box["w"] * width <= 3 * em:
        return False
    # Use the height of the candidate as a local scale. The tag sits above
    # the readout, while units and the value or the mode share its row.
    cy = box["y"] + box["h"] / 2
    tag = unit = reading = False
    for r in regions:
        kind = r["kind"]
        if kind not in ("Tag", "Unit", "Value", "Status"):
            continue
        p = r["rect"]
        gap = (box["x"] - p["x"] - p["w"]) * width / em
        dy = (cy - p["y"] - p["h"] / 2) * height / em
        if kind == "Tag" and -.5 <= gap < 4 and .6 <= dy <= 4:
            tag = True
        if .2 < gap <= 14 and abs(dy) <= 1:
            if kind == "Unit":
                unit = True
            if kind == "Value" or (kind == "Status" and r["remove"]):
                reading = True
    return tag and unit and reading


def fragment(img, rect):
    left, top, right, bottom = rect
    # Show the context to the left of the indicator, including the priority icon.
    area = (max(0, left - 340), max(0, top - 60),
            min(img.width, right + 65), min(img.height, bottom + 51))
    tile = img.crop(area)
    file = io.BytesIO()
    tile.save(file, "PNG")
    encoded = base64.b64encode(file.getvalue()).decode("ascii")
    style = "left:{:.3%};top:{:.3%};width:{:.3%};height:{:.3%}".format(
        (left - area[0]) / tile.width, (top - area[1]) / tile.height,
        (right - left) / tile.width, (bottom - top) / tile.height)
    return (f'<div class="tile"><img alt="Recorte do instrumento" '
            f'src="data:image/png;base64,{encoded}"><i style="{style}"></i></div>')


def inspect(folder):
    from PIL import Image
    data = load(folder / "quality.json")
    candidates = [r for r in data["regions"] if r["text"].strip().upper() in TYPES]
    if not candidates:
        return
    g = data["geometry"]
    with Image.open(folder / "comparison-original.png") as a, Image.open(folder / "normalized.png") as b:
        if a.size != b.size or list(a.size) != g["output_size"]:
            raise ValueError("Tamanhos incompatíveis em " + folder.name)
        for r in candidates:
            rect = position(g, r["rect"])
            line = [folder.name, data["source_page"], r["uid"], r["text"], r["kind"],
                    "retirar" if r["remove"] else "preservar"]
            source = position(g, r["rect"], original=True)
            if rect is None or source is None:
                yield line + ["", "", "", "fora do recorte"], ""
                continue
            before, after = (sum(im.crop(area).convert("L").histogram()[:128])
                             for im, area in ((a, source), (b, rect)))
            verdict = assess(r, before, after)
            if before and after and beside_readout(r, data["regions"], g["source_size"]):
                verdict = "revisar indicação ao lado do visor"
            yield (line + [str(rect), before, after, verdict],
                   fragment(a, source) + fragment(b, rect))


def report(root, dest):
    folders = sorted(f.parent for f in root.glob("*/quality.json"))
    if not folders:
        raise ValueError("Nenhuma inspeção na pasta")
    dest.mkdir(parents=True, exist_ok=False)
    cards, counts = [], Counter()
    pending = 0
    with (dest / "ocorrencias.csv").open("w", encoding="utf-8-sig", newline="") as stream:
        writer = csv.writer(stream, delimiter=";")
        writer.writerow(HEADER)
        for folder in folders:
            for line, images in inspect(folder):
                writer.writerow(csv_row(line))
                name, _, uid, text, kind, action = map(lambda value: html.escape(str(value)), line[:6])
                key = text.strip().upper()
                counts[key, action] += 1
                near = line[-1] == "revisar indicação ao lado do visor"
                pending += int(near)
                cards.append(f'<article data-type="{key}" data-action="{action}" data-near="{int(near)}"><h2>{name} · '
                             f'{text} <small>#{uid} · {kind}</small></h2><p>{action.capitalize()}'
                             f' · {line[-1]} · pixels escuros de {line[7]} para {line[8]}</p>'
                             f'<section>{images}</section></article>')
    totals = "".join(f'<option value="{c}">{c} · {counts[c,"retirar"]} retirar · '
                     f'{counts[c,"preservar"]} preservar</option>' for c in TYPES)
    body = HTML.replace("TOTAL", str(len(cards))).replace("PAGES", str(len(folders)))
    body = body.replace("PENDING", str(pending))
    (dest / "index.html").write_text(body.replace("OPTIONS", totals).replace("CARDS", "".join(cards)),
                                     encoding="utf-8")
    return counts


HTML = """<!doctype html><html lang="pt-BR"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Conferência dos alarmes</title><style>
*{box-sizing:border-box}body{font:16px/1.45 system-ui;color:#123347;background:#f4f7f9;margin:auto;
max-width:1060px;padding:24px}h1{line-height:1.15}h2{font-size:18px;margin:0}small{color:#496277}
nav,article{padding:16px;background:white;border:1px solid #d5e2eb;border-radius:9px;margin:14px 0}
article[data-near="1"]{border-left:5px solid #ac5114}nav{position:sticky;top:0;z-index:2;box-shadow:0 3px 12px #12334710}select,button{font:inherit;
padding:6px;background:white;border-radius:4px;border:1px solid #94aebd;margin-bottom:6px}
section{display:grid;grid-template-columns:1fr 1fr;gap:8px}img{width:100%;display:block}
.tile{position:relative;align-self:start}i{position:absolute;outline:2px solid #08589c;
outline-offset:3px}body.hide i{display:none}article p{margin:.25em 0 .6em}
</style><h1>Indicações de alarme</h1><p>TOTAL ocorrências registradas em PAGES telas inspecionadas.
O G18 nas páginas 132, 137 e 187 distingue o tipo de alarme do ícone de prioridade. Confira a posição,
o ícone e a moldura antes de decidir sobre uma letra preservada. L também pode indicar litro.</p>
<p>A medição conta pixels de luminância inferior a 128 na caixa identificada. Um campo claro pode conter
resíduos. A contagem não certifica a limpeza nem inclui letras que escaparam aos detectores.</p>
<p><strong>PENDING possíveis indicações junto a visores.</strong> A triagem procura uma sigla preservada
junto ao conjunto de tag, unidade e leitura ou modo. Confirme a função antes de alterar o fundo.</p>
<nav><select id="kind" aria-label="Indicação"><option value="">Todas as indicações</option>OPTIONS</select>
<select id="action" aria-label="Ação"><option value="">Todas as ações</option><option value="retirar">Retirar</option>
<option value="preservar">Preservar</option></select>
<label><input id="near" type="checkbox">Só avisos junto a visores</label>
<button onclick="document.body.classList.toggle('hide')">Mostrar ou ocultar marcas</button>
<b id="count" aria-live="polite"></b><section><strong>Captura J25</strong><strong>Fundo PI Vision</strong></section></nav>
CARDS<script>
const kind=document.querySelector('#kind'),action=document.querySelector('#action'),near=document.querySelector('#near');
function update(){let n=0;for(const row of document.querySelectorAll('article')){
row.hidden=!!((kind.value&&row.dataset.type!==kind.value)||(action.value&&row.dataset.action!==action.value)||(near.checked&&row.dataset.near!=="1"));
if(!row.hidden)n++}document.querySelector('#count').textContent=n+' de TOTAL'}
kind.onchange=action.onchange=near.onchange=update;update()
</script></html>"""


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("inspecoes", type=Path)
    parser.add_argument("destino", type=Path)
    args = parser.parse_args()
    print(report(args.inspecoes, args.destino))
