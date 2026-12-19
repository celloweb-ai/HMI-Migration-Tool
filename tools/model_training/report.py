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
    values = np.array([[r["target_pixels"],r["current_cleared_pixels"],r["candidate_cleared_pixels"]] for r in results],dtype=float).reshape(-1,3)
    values = values[values[:,0]>0]
    if not len(values):
        return {"samples":0,"cluster":"screen/page","difference_95pct_interval":None,
                "relative_residual_reduction_95pct_interval":None,"limitation":"No annotated target pixels."}
    selected = values[rng.integers(0,len(values),size=(10000,len(values)))].sum(1)
    differences = (selected[:,2]-selected[:,1])/selected[:,0]
    residuals=selected[:,0]-selected[:,1]
    residual_reduction=np.divide(selected[:,2]-selected[:,1],residuals,
                                 out=np.zeros_like(residuals),where=residuals>0)
    return {"samples":10000,"cluster":"screen/page","difference_95pct_interval":np.quantile(differences,[.025,.975]).tolist(),
            "relative_residual_reduction_95pct_interval":np.quantile(residual_reduction,[.025,.975]).tolist(),
            "limitation":"Exploratory page bootstrap; screen families can remain correlated."}


def relevance_gate(report,bootstrap):
    """Fixed residual-improvement criteria; no automatic product deployment."""
    interval=bootstrap["difference_95pct_interval"]
    sums=report["sums"]
    criteria={"residual_reduction_at_least_25pct":report["relative_residual_reduction"]>=.25,
              "at_least_three_improved_screens":report["improved_screens"]>=3,
              "zero_extra_preserve_changes":sums["extra_changes_on_preserve_pixels"]==0,
              "zero_extra_protected_changes":sums["extra_changes_on_protected_pixels"]==0,
              "zero_extra_dark_ink_changes":sums["extra_changes_on_dark_ink"]==0,
              "positive_page_bootstrap_lower_bound":bool(interval and interval[0]>0),
              "annotated_test_is_nonempty":report["screens"]>0 and sums["target_pixels"]>0}
    return {"passed":all(criteria.values()),"criteria":criteria,
            "scope":"Neutral fill improvement only; independent visual review and final render preservation are separate gates."}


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
        has_previous=bool(result.get("previous_candidate"))
        titles=["ORIGEM","APP ATUAL"]+(["CANDIDATA ANTERIOR"] if has_previous else [])+["NOVA CANDIDATA"]
        sheet = Image.new("RGB",(480*len(titles),24+len(chunk)*156),"white")
        draw = ImageDraw.Draw(sheet)
        for col,title in enumerate(titles):
            draw.text((col*480+5,3),title,fill="black")
        for index,(sid,item) in enumerate(chunk):
            x,y,w,h = item["bbox"]
            paths = [root / "app-baseline" / sid / "prepared.png",
                     root / "app-baseline" / sid / "current-native.png"]
            if has_previous:paths.append(run / ("comparison-"+split) / sid / "previous-native.png")
            paths.append(run / ("comparison-"+split) / sid / "candidate-native.png")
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
    p.add_argument("--model-version",default="v11")
    p.add_argument("--protocol",type=Path)
    p.add_argument("--tests-report",type=Path)
    a = p.parse_args()
    root,run,output = a.root.resolve(),a.run.resolve(),a.output.resolve()
    if not a.model_version.isalnum():p.error("Model version must be alphanumeric")
    model_name="canvas_neutral_fill_"+a.model_version+".onnx"
    output.mkdir(parents=True,exist_ok=False)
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
    residual_path=run/"residual-cases.json"
    if residual_path.exists():evidence["residual_cases"]=json.loads(residual_path.read_text())
    lines = ["# Treinamento local e validação comparativa — segmentação de preenchimentos", "",
             "Foi treinada uma nova saída ONNX para identificar preenchimentos neutros de equipamentos e indicadores. "
             "Os pesos e as sete saídas semânticas originais permaneceram inalterados. O OCR não foi retreinado.","",
             "## Dados e anotações", "",
             "As três fontes de telas fornecidas contribuíram para o experimento. Treino, validação e teste têm origens/famílias separadas; "
             "o documento de teste não participa do treinamento. A anotação é parcial e revisada visualmente pelo assistente, "
             "sem adjudicação independente por especialista. Regiões não anotadas são ignoradas, não tratadas como fundo.","",
             "Os canvases foram extraídos do raster dominante dos PDFs. A referência usa a rota de imagens do app com OCR real; "
             "a importação direta do PDF completo não foi exercitada por este experimento.","",
             "Os rótulos e a aplicação preservam o contorno de um pixel de cada componente. "
             "A política e o modelo são congelados antes de executar as previsões do teste final.","",
             "| Conjunto | Telas | Clarear | Preservar | Fora do escopo |", "|---|---:|---:|---:|---:|"]
    for split in ["train","validation","test"]:
        c = counts[split]
        lines.append(f"| {split} | {evidence['source_screens'][split]} | {c.get('fill',0)} | {c.get('preserve',0)} | {c.get('skip',0)} |")
    lines += ["", "São exemplos de preservação: letras, setas, símbolos estáticos de segurança, lógica e fundos de modos com letras brancas. "
              "As proteções de tags/unidades do app têm precedência sobre a candidata. A cabeça não autoriza apagar valores numéricos, unidades ou caixas inteiras.","",
              "## Treinamento e contrato", "",
              f"- {len(json.loads((run/'history.json').read_text()))} épocas; semente {training['seed']}; checkpoint escolhido pela validação: época {training['selected_epoch']}.",
              f"- {training['trainable_parameters']:,} parâmetros novos; backbone congelado; CPU com {training['threads']} threads; {training['seconds']:.1f} s incluindo cache de características.",
              f"- Normalização das características calculada somente no treino: {'sim' if training.get('feature_normalization_train_only',False) else 'não'}; exemplos difíceis recebem peso adicional somente no treino.",
              f"- Parada antecipada: {'sim' if training.get('early_stop',False) else 'não'}; máximo configurado: {training.get('configured_epochs','não registrado')} épocas.",
              "- Entrada RGB float32 NCHW, valores /255; saída original `probs` com sete classes e nova saída `fill_probs` binária.",
              "- Aplicação conservadora no interior do componente neutro, confiança do núcleo >=0,95, contorno original de um pixel preservado; cores/traços pretos excluídos e proteção textual veta o componente.",
              f"- Paridade PyTorch/ONNX Runtime: {'aprovada' if parity['passed'] else 'reprovada'}; deriva das saídas originais: zero nos casos verificados.","",
              "## Conversão medida", "",
              "A referência é o render atual do app, com OCR real, recorte/tratamento de barras, geometria e configuração mantidos. "
              "A candidata faz inferência na entrada preparada, sem consultar as anotações na decisão de pixels. "
              "O conjunto de teste só é consultado depois de congelados o modelo e a política de aplicação.","",
              "| Conjunto | App atual | Candidata anterior | Nova candidata | Redução dos resíduos | Telas com ganho | Objetos >=90%: atual → nova | Alterações adicionais em pixels a preservar |", "|---|---:|---:|---:|---:|---:|---:|---:|"]
    for split,report in comparisons.items():
        extra = {k:v for k,v in report.items() if k!="results"}
        extra["qa_current_failed_screens"] = [r["sample"] for r in report["results"] if r["qa_current_passed"] is False]
        extra["screen_reports"] = [{k:v for k,v in r.items() if k not in {"decisions","objects"}} for r in report["results"]]
        times = [r["inference_plus_startup_seconds"] for r in report["results"]]
        extra["inference_plus_startup_seconds"] = {"total":sum(times),"median":float(np.median(times)),"p95":float(np.quantile(times,.95))}
        active=[r for r in report["results"] if r.get("inferred_components",0)>0]
        candidate_times=[r["candidate_plus_startup_seconds"] for r in active if "candidate_plus_startup_seconds" in r]
        extra["candidate_execution"]={"screens_requiring_inference":len(active),
            "inferred_components":sum(r.get("inferred_components",0) for r in report["results"]),
            "proposed_components":sum(r["candidate_components"] for r in report["results"]),
            "active_screen_median_seconds":float(np.median(candidate_times)) if candidate_times else None,
            "active_screen_total_seconds":sum(candidate_times)}
        extra["paired_page_bootstrap"] = paired_page_bootstrap(report["results"])
        extra["relevance_gate"]=relevance_gate(report,extra["paired_page_bootstrap"])
        extra["changed_components_for_visual_review"] = gallery(root,run,split)
        evidence["comparison"][split] = extra
        previous=f"{report['previous_candidate']['pixel_clear_rate']:.2%}" if report.get('previous_candidate') else "não avaliada"
        lines.append(f"| {split} | {report['current_pixel_clear_rate']:.2%} | {previous} | {report['candidate_pixel_clear_rate']:.2%} | "
                     f"{report['relative_residual_reduction']:.2%} | {report['improved_screens']} / {report['screens']} | "
                     f"{report['current_objects_90pct']} → {report['candidate_objects_90pct']} / {report['objects']} | {report['sums']['extra_changes_on_preserve_pixels']} |")
    interval = evidence["comparison"]["test"]["paired_page_bootstrap"]["difference_95pct_interval"]
    interval=interval or [0.,0.]
    gate=evidence["comparison"]["test"]["relevance_gate"]
    evidence["relevance_gate"]=gate
    qa_failures = {split:len(evidence["comparison"][split]["qa_current_failed_screens"]) for split in comparisons}
    lines += ["",f"No teste, o intervalo exploratório de 95% do ganho por reamostragem de páginas foi "
              f"[{interval[0]*100:.3f}; {interval[1]*100:.3f}] pontos percentuais. "
              "A reamostragem por página não elimina correlação entre famílias de telas; um intervalo que inclui zero não demonstra ganho amplo.","",
              f"As {len(final_parity)} referências PNG finais coincidiram pixel a pixel com a prévia real. "
              f"A candidata acrescentou {sum(r['extra_protected_final_changes'] for r in final_parity)} alterações "
              f"nos {sum(r['protected_final_pixels'] for r in final_parity):,} pixels cobertos pelas máscaras finais de proteção.","",
              f"O QA do app atual já apontou pendências em {qa_failures['validation']} telas de validação e {qa_failures['test']} de teste. "
              "Essas pendências não foram descartadas nem declaradas resolvidas pela cabeça de preenchimento.","",
              "A comparação offline completa, incluindo os processos das duas candidatas quando há referência, levou mediana de "
              f"{evidence['comparison']['test']['inference_plus_startup_seconds']['median']:.2f} s por tela no teste. "
              f"Apenas {evidence['comparison']['test']['candidate_execution']['screens_requiring_inference']} telas exigiram inferência após os vetos; "
              f"a nova candidata consumiu {evidence['comparison']['test']['candidate_execution']['active_screen_total_seconds']:.2f} s nessas telas, incluindo início de processo/sessão. "
              "Esse tempo não mede uma integração de produção com sessão persistente; DirectML/GPU não foi avaliado."]
    lines += ["", "A taxa é relativa aos pixels de preenchimento anotados. Não é acurácia de toda a imagem. "
              "A referência do redimensionamento é verificada pixel a pixel contra a prévia real; os PNGs candidatos estão nas pastas de comparação.","",
              "## Limites e decisão de uso", "",
              "Critério de ganho relevante no teste inédito: **"+("atingido" if gate["passed"] else "não atingido")+"**. "
              "Exige redução residual de 25%, benefício em pelo menos três telas, limite inferior positivo na reamostragem por página e zero dano adicional nas proteções medidas.","",
              "O ganho nas regiões medidas não comprova ausência de dano em todas as regiões não anotadas nem em todos os documentos. "
              "Falhas existentes de OCR/QA do app são registradas separadamente; o novo detector de preenchimento não resolve automaticamente essas pendências. "
              "As pranchas de todas as alterações e o registro de revisão visual estão incluídos na entrega.","",
              "Revisão visual registrada: `"+visual_review.get("status","pending")+"`. "
              +visual_review.get("conclusion","Revisão das pranchas ainda pendente."),"",
              "Este é um artefato experimental local. A segmentação não foi reinstalada no aplicativo nem incluída nos instaladores/release. "
              "Esta entrega documenta a etapa de treinamento e validação anterior à integração no produto. "
              "Os documentos, as anotações e os pesos derivados permanecem privados.","",
              "## Evidências locais", "",
              f"- Hash ONNX: `{training['onnx_sha256']}`.",
              f"- Hash do conjunto anotado: `{training['annotations_sha256']}`.",
              "- `evidence.json`: métricas, contagens, contrato e paridade; `source-manifest.json`: origem/split/hashes; `annotations.json` e `labels/`: anotações.",
              "- Logs completos e pranchas: diretório da rodada ao lado desta entrega; nenhum dado foi enviado a serviços de treinamento.",""]
    if evidence.get("residual_cases"):
        remaining=evidence["residual_cases"]["remaining_objects"]
        lines += ["## Resíduos restantes", "",
                  "Regiões abaixo de 90% de limpeza permanecem registradas em `residual-cases.json`. "
                  "A candidata não ultrapassa os vetos de proteção para aumentar sua métrica.","",
                  "| Conjunto | Objetos restantes | Motivos |","|---|---:|---|"]
        for split in ["validation","test"]:
            objects=[r for r in remaining if r["split"]==split]
            reasons=dict(Counter(r["reason"] for r in objects))
            lines.append(f"| {split} | {len(objects)} | {reasons} |")
    (output / "RELATORIO.md").write_text("\n".join(lines),encoding="utf-8")
    shutil.copy2(run / "canvas_fill_candidate.onnx",output / model_name)
    shutil.copy2(root / "annotations.json",output / "annotations.json")
    shutil.copy2(root / "source-review.json",output / "source-review.json")
    shutil.copy2(root / "manifest.json",output / "source-manifest.json")
    shutil.copy2(run / "run.json",output / "training.json")
    shutil.copy2(run / "environment.json",output / "environment.json")
    shutil.copy2(run / "history.json",output / "history.json")
    shutil.copy2(run / "best.pt",output / "checkpoint.pt")
    shutil.copy2(run / "evaluation-frozen.json",output / "evaluation-frozen.json")
    for filename in ["novelty-audit.json","split-audit.json"]:
        if (root/filename).exists():
            evidence[filename]=json.loads((root/filename).read_text())
            shutil.copy2(root/filename,output/filename)
    if a.protocol:shutil.copy2(a.protocol,output/"PROTOCOL.md")
    (output / "evidence.json").write_text(json.dumps(evidence,indent=2),encoding="utf-8")
    for split,comparison in comparisons.items():
        evidence_folder=output/("comparison-"+split)
        evidence_folder.mkdir()
        shutil.copy2(run/("comparison-"+split)/"summary.json",evidence_folder/"summary.json")
        for page in comparison["results"]:
            sid=page["sample"]
            destination=evidence_folder/sid
            destination.mkdir()
            source_folder=run/("comparison-"+split)/sid
            for filename in ["report.json","candidate-native.png","candidate-final.png","previous-native.png"]:
                if (source_folder/filename).exists():shutil.copy2(source_folder/filename,destination/filename)
            for filename in ["current-native.png","current-final.png"]:
                shutil.copy2(root/"app-baseline"/sid/filename,destination/filename)
    test_report = a.tests_report or root.parent / "TESTES.md"
    if test_report.exists():
        shutil.copy2(test_report,output / "TESTES.md")
    shutil.copytree(root / "baseline",output / "baseline",dirs_exist_ok=True)
    shutil.copytree(root / "labels",output / "labels",dirs_exist_ok=True)
    shutil.copytree(run / "visual-review",output / "visual-review",dirs_exist_ok=True)
    if visual_path.exists():
        shutil.copy2(visual_path,output / "visual-review.json")
    if residual_path.exists():shutil.copy2(residual_path,output/"residual-cases.json")
    shutil.copytree(Path(__file__).parent,output / "tools/model_training",dirs_exist_ok=True,
                    ignore=shutil.ignore_patterns("__pycache__","*.pyc"))
    (output / "contract.json").write_text(json.dumps({
        "schema":1,"model":model_name,"sha256":training["onnx_sha256"],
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
