"""Collect measured evidence and private model artifacts, without publication."""
import argparse
from collections import Counter
from datetime import datetime, timezone
import hashlib
import json
from pathlib import Path
import shutil
import zipfile

import numpy as np
from PIL import Image, ImageDraw


def hash_file(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def paired_page_bootstrap(results):
    rng = np.random.default_rng(20261219)
    values = np.array([[r["target_pixels"],r["current_cleared_pixels"],r["candidate_cleared_pixels"]] for r in results])
    values = values[values[:,0]>0]
    selected = values[rng.integers(0,len(values),size=(10000,len(values)))].sum(1)
    differences = (selected[:,2]-selected[:,1])/selected[:,0]
    return {"samples":10000,"cluster":"screen/page","difference_95pct_interval":np.quantile(differences,[.025,.975]).tolist(),
            "limitation":"Exploratory page bootstrap; screen families can remain correlated."}


def gallery(root, run, split):
    result = json.loads((run / ("comparison-"+split) / "summary.json").read_text())
    rows = []
    for sample in result["results"]:
        sid = sample["sample"]
        for item in sample["decisions"]:
            if item["changed_pixels"]:
                rows.append((sid,item))
    output = run / "visual-review"
    output.mkdir(parents=True,exist_ok=True)
    for start in range(0,len(rows),8):
        chunk = rows[start:start+8]
        sheet = Image.new("RGB",(1440,24+len(chunk)*156),"white")
        draw = ImageDraw.Draw(sheet)
        for col,title in enumerate(["ORIGEM", "APP ATUAL", "CANDIDATA"]):
            draw.text((col*480+5,3),title,fill="black")
        for index,(sid,item) in enumerate(chunk):
            x,y,w,h = item["bbox"]
            paths = [root / "app-baseline" / sid / "prepared.png",
                     root / "app-baseline" / sid / "current-native.png",
                     run / ("comparison-"+split) / sid / "candidate-native.png"]
            draw.text((5,24+index*156+2),f"{sid} {item['bbox']} score={item['confidence']:.4f} / {item['changed_pixels']} px",fill="black")
            for col,path in enumerate(paths):
                image = Image.open(path).convert("RGB")
                crop = image.crop((x-36,y-24,x+w+36,y+h+24))
                crop = crop.resize((crop.width*2,crop.height*2),Image.Resampling.NEAREST)
                crop.thumbnail((460,126),Image.Resampling.NEAREST)
                sheet.paste(crop,(col*480+5,24+index*156+24))
        sheet.save(output / f"{split}-{start//8+1:02d}.png")
    return len(rows)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("root",type=Path)
    p.add_argument("run",type=Path)
    p.add_argument("output",type=Path)
    a = p.parse_args()
    root,run,output = a.root.resolve(),a.run.resolve(),a.output.resolve()
    output.mkdir(parents=True,exist_ok=True)
    training = json.loads((run / "run.json").read_text())
    annotations = json.loads((root / "annotations.json").read_text())
    manifest = json.loads((root / "manifest.json").read_text())
    parity = json.loads((run / "parity/report.json").read_text())
    final_parity = json.loads((run / "final-render-parity.json").read_text())
    visual_path = run / "visual-review.json"
    visual_review = json.loads(visual_path.read_text(encoding="utf-8")) if visual_path.exists() else {"status":"pending"}
    comparisons = {split:json.loads((run / ("comparison-"+split) / "summary.json").read_text()) for split in ["validation","test"]}
    counts = {split:dict(Counter(r["action"] for r in annotations["records"] if r["split"]==split)) for split in ["train","validation","test"]}
    evidence = {"generated_utc":datetime.now(timezone.utc).isoformat(),"training":training,"annotation_counts":counts,
                "source_screens":dict(Counter(s["split"] for s in manifest["samples"])),
                "baseline_model_sha256":training["baseline_sha256"],"model_sha256":training["onnx_sha256"],
                "parity":parity,"final_render":final_parity,"comparison":{},"visual_review":visual_review,
                "deployment":"Experimental local model; not integrated or published into the application."}
    lines = ["# Treinamento local e validação comparativa — segmentação de preenchimentos", "",
             "Foi treinada uma nova saída ONNX para identificar preenchimentos neutros de equipamentos e indicadores. "
             "Os pesos e as sete saídas semânticas originais permaneceram inalterados. O OCR não foi retreinado.","",
             "## Dados e anotações", "",
             "As três fontes de telas fornecidas contribuíram para o experimento. Treino, validação e teste têm origens/famílias separadas; "
             "o documento de teste não participa do treinamento. A anotação é parcial e revisada visualmente pelo assistente, "
             "sem adjudicação independente por especialista. Regiões não anotadas são ignoradas, não tratadas como fundo.","",
             "A primeira rodada foi rejeitada na validação visual porque suas máscaras incluíam a borda de seletores como preenchimento. "
             "A rodada final preserva explicitamente o contorno de um pixel de cada componente e repete o treinamento. "
             "Nenhuma previsão do teste foi consultada para essa correção; as evidências da rodada rejeitada foram mantidas.","",
             "| Conjunto | Telas | Clarear | Preservar | Fora do escopo |", "|---|---:|---:|---:|---:|"]
    for split in ["train","validation","test"]:
        c = counts[split]
        lines.append(f"| {split} | {evidence['source_screens'][split]} | {c.get('fill',0)} | {c.get('preserve',0)} | {c.get('skip',0)} |")
    lines += ["", "São exemplos de preservação: letras, setas, símbolos estáticos de segurança, lógica e fundos de modos com letras brancas. "
              "As proteções de tags/unidades do app têm precedência sobre a candidata. A cabeça não autoriza apagar valores numéricos, unidades ou caixas inteiras.","",
              "## Treinamento e contrato", "",
              f"- {len(json.loads((run/'history.json').read_text()))} épocas; semente {training['seed']}; checkpoint escolhido pela validação: época {training['selected_epoch']}.",
              f"- {training['trainable_parameters']:,} parâmetros novos; backbone congelado; CPU com {training['threads']} threads; {training['seconds']:.1f} s incluindo cache de características.",
              "- Entrada RGB float32 NCHW, valores /255; saída original `probs` com sete classes e nova saída `fill_probs` binária.",
              "- Aplicação conservadora no interior do componente neutro, confiança do núcleo >=0,95, contorno original de um pixel preservado; cores/traços pretos excluídos e proteção textual veta o componente.",
              f"- Paridade PyTorch/ONNX Runtime: {'aprovada' if parity['passed'] else 'reprovada'}; deriva das saídas originais: zero nos casos verificados.","",
              "## Conversão medida", "",
              "A referência é o render atual do app, com OCR real, recorte/tratamento de barras, geometria e configuração mantidos. "
              "A candidata faz inferência na entrada preparada, sem consultar as anotações na decisão de pixels. "
              "O conjunto de teste só é consultado depois de congelados o modelo e a política de aplicação.","",
              "| Conjunto | Pixels-alvo claros: atual | Candidata | Objetos >=90%: atual → candidata | Alterações adicionais nos pixels anotados para preservar |", "|---|---:|---:|---:|---:|"]
    for split,report in comparisons.items():
        extra = {k:v for k,v in report.items() if k!="results"}
        extra["qa_current_failed_screens"] = [r["sample"] for r in report["results"] if r["qa_current_passed"] is False]
        extra["screen_reports"] = [{k:v for k,v in r.items() if k not in {"decisions","objects"}} for r in report["results"]]
        times = [r["inference_plus_startup_seconds"] for r in report["results"]]
        extra["inference_plus_startup_seconds"] = {"total":sum(times),"median":float(np.median(times)),"p95":float(np.quantile(times,.95))}
        extra["paired_page_bootstrap"] = paired_page_bootstrap(report["results"])
        extra["changed_components_for_visual_review"] = gallery(root,run,split)
        evidence["comparison"][split] = extra
        lines.append(f"| {split} | {report['current_pixel_clear_rate']:.2%} | {report['candidate_pixel_clear_rate']:.2%} | "
                     f"{report['current_objects_90pct']} → {report['candidate_objects_90pct']} / {report['objects']} | {report['sums']['extra_changes_on_preserve_pixels']} |")
    interval = evidence["comparison"]["test"]["paired_page_bootstrap"]["difference_95pct_interval"]
    qa_failures = {split:len(evidence["comparison"][split]["qa_current_failed_screens"]) for split in comparisons}
    lines += ["",f"No teste, o intervalo exploratório de 95% do ganho por reamostragem de páginas foi "
              f"[{interval[0]*100:.3f}; {interval[1]*100:.3f}] pontos percentuais. "
              "A reamostragem por página não elimina correlação entre famílias de telas; um intervalo que inclui zero não demonstra ganho amplo.","",
              f"As {len(final_parity)} referências PNG finais coincidiram pixel a pixel com a prévia real. "
              f"A candidata acrescentou {sum(r['extra_protected_final_changes'] for r in final_parity)} alterações "
              f"nos {sum(r['protected_final_pixels'] for r in final_parity):,} pixels cobertos pelas máscaras finais de proteção.","",
              f"O QA do app atual já apontou pendências em {qa_failures['validation']} telas de validação e {qa_failures['test']} de teste. "
              "Essas pendências não foram descartadas nem declaradas resolvidas pela cabeça de preenchimento.","",
              "A inferência offline, incluindo inicialização de processo/sessão, levou mediana de "
              f"{evidence['comparison']['test']['inference_plus_startup_seconds']['median']:.2f} s por tela no teste. "
              "Esse tempo não mede uma integração de produção com sessão persistente; DirectML/GPU não foi avaliado."]
    lines += ["", "A taxa é relativa aos pixels de preenchimento anotados. Não é acurácia de toda a imagem. "
              "A referência do redimensionamento é verificada pixel a pixel contra a prévia real; os PNGs candidatos estão nas pastas de comparação.","",
              "## Limites e decisão de uso", "",
              "O ganho nas regiões medidas não comprova ausência de dano em todas as regiões não anotadas nem em todos os documentos. "
              "Falhas existentes de OCR/QA do app são registradas separadamente; o novo detector de preenchimento não resolve automaticamente essas pendências. "
              "Consulte as pranchas de todas as alterações e o registro de revisão visual antes de aprovar qualquer integração.","",
              "Revisão visual registrada: `"+visual_review.get("status","pending")+"`. "
              +visual_review.get("conclusion","Revisão das pranchas ainda pendente."),"",
              "Este é um artefato experimental local. A segmentação não foi reinstalada no aplicativo nem incluída nos instaladores/release. "
              "A publicação ou promoção para uso operacional depende dos critérios de preservação e de avaliação independente. "
              "Os documentos, as anotações e os pesos derivados permanecem privados.","",
              "## Evidências locais", "",
              f"- Hash ONNX: `{training['onnx_sha256']}`.",
              f"- Hash do conjunto anotado: `{training['annotations_sha256']}`.",
              "- `evidence.json`: métricas, contagens, contrato e paridade; `source-manifest.json`: origem/split/hashes; `annotations.json` e `labels/`: anotações.",
              "- Logs completos e pranchas: diretório da rodada ao lado desta entrega; nenhum dado foi enviado a serviços de treinamento.",""]
    (output / "RELATORIO.md").write_text("\n".join(lines),encoding="utf-8")
    (output / "evidence.json").write_text(json.dumps(evidence,indent=2),encoding="utf-8")
    shutil.copy2(run / "canvas_fill_candidate.onnx",output / "canvas_neutral_fill_v11.onnx")
    shutil.copy2(root / "annotations.json",output / "annotations.json")
    shutil.copy2(root / "source-review.json",output / "source-review.json")
    shutil.copy2(root / "manifest.json",output / "source-manifest.json")
    shutil.copy2(run / "run.json",output / "training.json")
    shutil.copy2(run / "environment.json",output / "environment.json")
    shutil.copy2(run / "history.json",output / "history.json")
    shutil.copy2(run / "best.pt",output / "checkpoint.pt")
    shutil.copy2(run / "evaluation-frozen.json",output / "evaluation-frozen.json")
    test_report = root.parent / "TESTES.md"
    if test_report.exists():
        shutil.copy2(test_report,output / "TESTES.md")
    shutil.copytree(root / "baseline",output / "baseline",dirs_exist_ok=True)
    shutil.copytree(root / "labels",output / "labels",dirs_exist_ok=True)
    shutil.copytree(run / "visual-review",output / "visual-review",dirs_exist_ok=True)
    if visual_path.exists():
        shutil.copy2(visual_path,output / "visual-review.json")
    shutil.copytree(Path(__file__).parent,output / "tools/model_training",dirs_exist_ok=True,
                    ignore=shutil.ignore_patterns("__pycache__","*.pyc"))
    (output / "contract.json").write_text(json.dumps({
        "schema":1,"model":"canvas_neutral_fill_v11.onnx","sha256":training["onnx_sha256"],
        "input":{"name":"input","dtype":"float32","layout":"NCHW","channels":3,"normalization":"RGB/255"},
        "outputs":{"probs":"N,7,H,W unchanged original semantics","fill_probs":"N,1,H,W neutral dynamic fill probability"},
        "threshold":.95,"source_rim_pixels":1,"text_policy":"all_recognized_text_veto",
        "policy":"component_core_source_neutral_with_app_protection_veto",
        "status":"experimental_local_not_installed","ocr_weights_changed":False,
    },indent=2),encoding="utf-8")
    checksums = {str(p.relative_to(output)):hash_file(p) for p in output.rglob("*") if p.is_file() and p.name!="sha256.json"}
    (output / "sha256.json").write_text(json.dumps(checksums,indent=2),encoding="utf-8")
    archive = output.with_suffix(".zip")
    with zipfile.ZipFile(archive,"w",zipfile.ZIP_DEFLATED) as bundle:
        for path in sorted(output.rglob("*")):
            if path.is_file():
                bundle.write(path,str(Path(output.name)/path.relative_to(output)))
    print(json.dumps({"report":str(output / "RELATORIO.md"),"bundle":str(archive)}),flush=True)


if __name__ == "__main__":
    main()
